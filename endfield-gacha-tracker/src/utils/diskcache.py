"""
Chromium Disk Cache v2.1 讀取器（Python 版）
參考：HoYo.Gacha crates/diskcache（lgou2w/HoYo.Gacha）

用途：從終末地遊戲客戶端的 Chromium webCache 中自動提取抽卡紀錄 URL。
游戲用的是 Chromium 內嵌瀏覽器，訪問過抽卡紀錄頁後，URL（含 authKey）
會留在磁碟快取的 key 中，可直接讀取而不需要代理。

Chromium Cache v2.1 格式（小端）：
  index file  magic = 0xC103CAC3
  block file  magic = 0xC104CAC3
  data_1 存 EntryStore（256 bytes / entry）
  data_2 存長 key（> 232 bytes 的 URL）
"""

import os
import re
import struct
import datetime
from typing import Optional
from src.utils.logger import get_logger

logger = get_logger(__name__)

# ── 常數 ──────────────────────────────────────────────────────────────────

INDEX_MAGIC   = 0xC103CAC3
BLOCK_MAGIC   = 0xC104CAC3
BLOCK_HEADER_SIZE = 8192
ENTRY_SIZE    = 256
BLOCK_KEY_SIZE = 256 - 24 * 4   # 160 bytes inline key
CHROMIUM_EPOCH_DELTA = 11_644_473_600  # 1601→1970 秒差
MAX_KEY_AGE_DAYS = 2  # 只接受 2 天內的紀錄

# 終末地（及常見格式）抽卡 URL pattern
# 實際 domain 待官方確認後更新
GACHA_URL_PATTERN = re.compile(
    r'https?://[^\s]*(?:hypergryph|endfield|enf)[^\s]*\?[^\s]*(?:authKey|token)=[^\s]+',
    re.IGNORECASE,
)

# 終末地 webCache 可能的路徑（依官方客戶端確認後修正）
_ENDFIELD_CACHE_CANDIDATES = [
    # 鷹角 PC 客戶端（常見安裝路徑）
    os.path.join(os.environ.get('LOCALAPPDATA', ''), 'Hypergryph', 'Endfield'),
    os.path.join(os.environ.get('LOCALAPPDATA', ''), 'hypergryph', 'endfield'),
    # Steam 版（若有）
    os.path.join(os.environ.get('PROGRAMFILES(X86)', ''), 'Steam', 'steamapps', 'common', 'ArknightsEndfield'),
]


# ── 位址解碼 ──────────────────────────────────────────────────────────────

class Addr:
    """Chromium cache 位址（32-bit 編碼）"""
    __slots__ = ('value',)

    def __init__(self, value: int):
        self.value = value

    @property
    def is_initialized(self) -> bool:
        return bool(self.value & 0x80000000)

    @property
    def is_separate_file(self) -> bool:
        return (self.value >> 28) == 0

    @property
    def is_block_file(self) -> bool:
        return self.is_initialized and not self.is_separate_file

    @property
    def file_type(self) -> int:
        return (self.value >> 28) & 0x7

    @property
    def file_number(self) -> int:
        return self.value & 0x0FFFFFFF if self.is_separate_file else (self.value >> 16) & 0xFF

    @property
    def block_size(self) -> int:
        sizes = {1: 36, 2: 256, 3: 1024, 4: 4096, 5: 8, 6: 104, 7: 48}
        return sizes.get(self.file_type, 0)

    @property
    def start_block(self) -> int:
        return self.value & 0xFFFF

    @property
    def num_blocks(self) -> int:
        return ((self.value >> 16) & 0x3) + 1


# ── 檔案讀取 ─────────────────────────────────────────────────────────────

def _read_index_addrs(data_folder: str) -> list[Addr]:
    """讀取 index 檔案，回傳位址表。"""
    path = os.path.join(data_folder, 'index')
    if not os.path.isfile(path):
        return []
    with open(path, 'rb') as f:
        raw = f.read()
    if len(raw) < 40:
        return []
    magic, version = struct.unpack_from('<II', raw, 0)
    if magic != INDEX_MAGIC:
        logger.debug('index magic mismatch: 0x%08X', magic)
        return []
    if version not in (0x20000, 0x20001):
        logger.debug('unsupported index version: 0x%08X', version)
        return []
    # header: 10 × u32 + 1 × u64 = 48 bytes
    table_count = struct.unpack_from('<I', raw, 8)[0]
    addr_offset = 48
    addrs = []
    for i in range(min(table_count, (len(raw) - addr_offset) // 4)):
        val, = struct.unpack_from('<I', raw, addr_offset + i * 4)
        a = Addr(val)
        if a.is_initialized:
            addrs.append(a)
    return addrs


def _read_block_file(data_folder: str, filename: str) -> Optional[bytes]:
    """讀取 block 檔案（data_1 / data_2），回傳資料區段（去掉 8192 byte header）。"""
    path = os.path.join(data_folder, filename)
    if not os.path.isfile(path):
        return None
    with open(path, 'rb') as f:
        raw = f.read()
    if len(raw) < BLOCK_HEADER_SIZE + 4:
        return None
    magic, = struct.unpack_from('<I', raw, 0)
    if magic != BLOCK_MAGIC:
        logger.debug('%s magic mismatch: 0x%08X', filename, magic)
        return None
    return raw[BLOCK_HEADER_SIZE:]


# ── EntryStore 解析 ───────────────────────────────────────────────────────

def _parse_entry_store(data: bytes, offset: int):
    """
    從 data_1 data 中讀取一個 EntryStore（256 bytes）。
    回傳 (creation_time_us, key_len, long_key_addr, inline_key_bytes) 或 None。
    """
    if offset + ENTRY_SIZE > len(data):
        return None
    chunk = data[offset:offset + ENTRY_SIZE]
    # hash(4) + next(4) + rankings_node(4) + reuse(4) + refetch(4) + state(4)
    # + creation_time(8) + key_len(4) + long_key(4) + data_size[4](16) + data_addr[4](16)
    # + flags(4) + pad[4](16) + self_hash(4) + key[160]
    fmt = '<IIIIII Q i I 4I 4I I 4i I 160s'
    try:
        fields = struct.unpack_from(fmt, chunk)
    except struct.error:
        return None
    creation_time_us = fields[6]   # u64 微秒
    key_len          = fields[7]   # i32
    long_key_val     = fields[8]   # u32 → Addr
    inline_key       = fields[-1]  # bytes[160]
    return creation_time_us, key_len, Addr(long_key_val), inline_key


def _chromium_us_to_timestamp(chromium_us: int) -> float:
    """Chromium 微秒（自 1601-01-01）→ Unix 秒。"""
    return chromium_us / 1_000_000 - CHROMIUM_EPOCH_DELTA


# ── 主要收集函式 ──────────────────────────────────────────────────────────

def collect_gacha_urls_from_cache(data_folder: str) -> list[dict]:
    """
    從指定的 Chromium Cache_Data 目錄中收集所有符合 gacha URL 格式的 key。

    :param data_folder: 含 index / data_1 / data_2 的目錄路徑
    :return: [{'url': str, 'timestamp': float}] 按時間戳降序
    """
    addrs = _read_index_addrs(data_folder)
    if not addrs:
        return []

    data1 = _read_block_file(data_folder, 'data_1')
    data2 = _read_block_file(data_folder, 'data_2')
    if data1 is None:
        return []

    now_ts = datetime.datetime.now().timestamp()
    results = []

    for addr in addrs:
        if not addr.is_block_file or addr.file_type != 2:  # data_1 是 type=2 (256 bytes/block)
            continue
        offset = addr.start_block * addr.block_size
        entry = _parse_entry_store(data1, offset)
        if entry is None:
            continue

        creation_us, key_len, long_key_addr, inline_key = entry
        ts = _chromium_us_to_timestamp(creation_us)

        # 過濾過期紀錄
        if ts <= 0 or (now_ts - ts) > MAX_KEY_AGE_DAYS * 86400:
            continue

        # 讀取 key
        key_str = None
        if long_key_addr.is_initialized and data2 is not None:
            # 長 key 存在 data_2
            off2 = long_key_addr.start_block * long_key_addr.block_size
            end2 = off2 + long_key_addr.num_blocks * long_key_addr.block_size
            if end2 <= len(data2):
                raw_key = data2[off2:end2]
                key_len_safe = max(0, min(key_len, len(raw_key)))
                try:
                    key_str = raw_key[:key_len_safe].decode('utf-8', errors='ignore').rstrip('\x00')
                except Exception:
                    pass
        else:
            # 短 key 嵌入在 EntryStore
            key_len_safe = max(0, min(key_len, BLOCK_KEY_SIZE))
            try:
                key_str = inline_key[:key_len_safe].decode('utf-8', errors='ignore').rstrip('\x00')
            except Exception:
                pass

        if key_str and GACHA_URL_PATTERN.search(key_str):
            m = GACHA_URL_PATTERN.search(key_str)
            results.append({'url': m.group(0), 'timestamp': ts})

    results.sort(key=lambda x: x['timestamp'], reverse=True)
    logger.info('Found %d gacha URL(s) in cache: %s', len(results), data_folder)
    return results


def find_webcache_folders(base_path: str) -> list[str]:
    """
    在 base_path 下找出最新版本的 webCaches/x.y.z/Cache/Cache_Data 目錄。
    版本目錄格式：x.y.z 或 x.y.z.a，取最新。
    """
    webcaches_dir = os.path.join(base_path, 'webCaches')
    if not os.path.isdir(webcaches_dir):
        # 也嘗試不同大小寫或子目錄
        for sub in os.listdir(base_path) if os.path.isdir(base_path) else []:
            if 'webcache' in sub.lower():
                webcaches_dir = os.path.join(base_path, sub)
                break
        else:
            return []

    def parse_ver(name: str):
        parts = name.split('.')
        try:
            return tuple(int(p) for p in parts)
        except ValueError:
            return (0,)

    ver_dirs = []
    try:
        for entry in os.scandir(webcaches_dir):
            if entry.is_dir() and re.match(r'^\d+\.\d+', entry.name):
                ver_dirs.append(entry.name)
    except PermissionError:
        return []

    ver_dirs.sort(key=parse_ver, reverse=True)

    results = []
    for v in ver_dirs:
        cache_data = os.path.join(webcaches_dir, v, 'Cache', 'Cache_Data')
        if os.path.isdir(cache_data) and os.path.isfile(os.path.join(cache_data, 'index')):
            results.append(cache_data)
    return results


def auto_find_gacha_url() -> Optional[str]:
    """
    自動掃描終末地遊戲客戶端 webCache，回傳最新的抽卡紀錄 URL。
    找不到時回傳 None。
    """
    for base in _ENDFIELD_CACHE_CANDIDATES:
        if not os.path.isdir(base):
            continue
        logger.info('Scanning cache base: %s', base)
        for cache_data_folder in find_webcache_folders(base):
            urls = collect_gacha_urls_from_cache(cache_data_folder)
            if urls:
                url = urls[0]['url']
                logger.info('Auto-detected gacha URL (ts=%.0f)', urls[0]['timestamp'])
                return url

    logger.info('Auto-detection: no gacha URL found in known cache paths')
    return None


def scan_custom_path(path: str) -> Optional[str]:
    """
    掃描使用者自訂路徑，支援直接指向 Cache_Data 或上層目錄。
    """
    if os.path.isfile(os.path.join(path, 'index')):
        urls = collect_gacha_urls_from_cache(path)
        return urls[0]['url'] if urls else None

    for cache_data_folder in find_webcache_folders(path):
        urls = collect_gacha_urls_from_cache(cache_data_folder)
        if urls:
            return urls[0]['url']
    return None
