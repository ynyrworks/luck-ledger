"""
EndfieldApiClient
負責呼叫終末地抽卡紀錄 API，支援分頁翻頁。

分頁設計參考 HoYo.Gacha（lgou2w）：
  - 使用 end_id 遊標分頁（非 seq_id）
  - 每 5 頁暫停 500ms 避免風控
  - 只對「請求過於頻繁」(-110) 做指數退避重試
  - 認證失敗 (-101) 立即停止，不重試

API 端點基於社群已知資訊（daydreamer-json/ak-endfield-gacha-link-gen）。
若官方 API 改版，只需修改此模組，其他層不受影響。
"""

import time
import requests
from typing import Optional, Callable
from src.utils.logger import get_logger
from src.utils.security import sanitize_for_log

logger = get_logger(__name__)

# ── Pool type 對應表 ───────────────────────────────────────────────────────

POOL_TYPE_MAP = {
    'character_up':       'LIMITED_CHAR',
    'character_standard': 'NORMAL_CHAR',
    'weapon_up':          'LIMITED_EQUIP',
    'weapon_standard':    'NORMAL_EQUIP',
    'beginner':           'NEWCOMER',
}

POOL_TYPE_REVERSE = {v: k for k, v in POOL_TYPE_MAP.items()}
ALL_POOL_TYPES = list(POOL_TYPE_MAP.keys())

# ── 端點 ───────────────────────────────────────────────────────────────────
# 終末地 API 端點（基於社群資訊，正式開服後確認）
BASE_URL = 'https://enf-gs.hypergryph.com/aki/gacha/query'

# ── 分頁設定（參考 HoYo.Gacha scraper.rs）─────────────────────────────────
PAGE_SIZE = 20              # 每頁筆數
PAGINATION_THRESHOLD = 5   # 每 N 頁暫停一次
PAGINATION_SLEEP_MS = 500  # 暫停毫秒數

# ── 重試設定（參考 HoYo.Gacha requester.rs）──────────────────────────────
RETCODE_AUTHKEY_EXPIRED   = -101
RETCODE_TOO_FREQUENT      = -110
RETRY_MAX_ATTEMPTS        = 5
RETRY_MIN_SLEEP_S         = 0.2
RETRY_MAX_SLEEP_S         = 5.0
RETRY_TIMEOUT_INCREMENT_S = 5.0
DEFAULT_TIMEOUT_S         = 10.0


class AuthkeyExpiredError(Exception):
    """Token / authKey 已過期，需要重新取得。"""

class TooFrequentError(Exception):
    """請求過於頻繁（retcode -110）。"""

class ApiError(Exception):
    def __init__(self, retcode: int, message: str):
        super().__init__(f'API error {retcode}: {message}')
        self.retcode = retcode
        self.message = message


class EndfieldApiClient:
    def __init__(self, token: str, uid: str = '', server_id: str = '', channel_id: str = '1'):
        self.token = token
        self.uid = uid
        self.server_id = server_id
        self.channel_id = channel_id
        self._session = requests.Session()
        # 不使用代理，保護 authKey 安全（參考 HoYo.Gacha .no_proxy()）
        self._session.trust_env = False
        self._session.headers.update({'User-Agent': 'Mozilla/5.0'})

    def _build_params(self, pool_type: str, end_id: str = '0', size: int = PAGE_SIZE) -> dict:
        gacha_pool_id = POOL_TYPE_MAP.get(pool_type, pool_type)
        params = {
            'authKey':     self.token,
            'channelId':   self.channel_id,
            'gachaPoolId': gacha_pool_id,
            'endId':       end_id,
            'size':        size,
        }
        if self.uid:
            params['uid'] = self.uid
        if self.server_id:
            params['serverId'] = self.server_id
        return params

    def _request_once(self, pool_type: str, end_id: str, timeout: float) -> dict:
        """發一次請求，解析回應並依 retcode 拋出對應例外。"""
        params = self._build_params(pool_type, end_id)
        try:
            resp = self._session.get(BASE_URL, params=params, timeout=timeout)
            resp.raise_for_status()
            data = resp.json()
        except requests.RequestException as e:
            raise ApiError(0, str(e)) from e

        retcode = data.get('code', data.get('retcode', 0))
        message = data.get('msg', data.get('message', ''))

        if retcode in (0, 200):
            return data

        if retcode == RETCODE_AUTHKEY_EXPIRED or 'authkey' in message.lower():
            raise AuthkeyExpiredError('authKey 已過期，請重新取得抽卡紀錄 URL。')

        if retcode == RETCODE_TOO_FREQUENT or 'frequent' in message.lower():
            raise TooFrequentError()

        raise ApiError(retcode, message)

    def _request_with_retry(self, pool_type: str, end_id: str) -> dict:
        """
        帶指數退避的重試（只對 TooFrequentError 重試，其他直接拋出）。
        參考 HoYo.Gacha requester.rs request_with_retry()。
        """
        timeout = DEFAULT_TIMEOUT_S
        sleep_s = RETRY_MIN_SLEEP_S

        for attempt in range(1, RETRY_MAX_ATTEMPTS + 1):
            try:
                return self._request_once(pool_type, end_id, timeout)
            except TooFrequentError:
                if attempt >= RETRY_MAX_ATTEMPTS:
                    raise
                logger.warning('請求過於頻繁，第 %d 次重試，等待 %.1fs...', attempt, sleep_s)
                time.sleep(sleep_s)
                sleep_s = min(sleep_s * 2, RETRY_MAX_SLEEP_S)
                timeout += RETRY_TIMEOUT_INCREMENT_S
            # AuthkeyExpiredError / ApiError 直接往上拋

        raise TooFrequentError('超過最大重試次數')

    @staticmethod
    def _extract_list(data: dict) -> list[dict]:
        """從 API 回應中取出紀錄列表（相容不同欄位名稱）。"""
        inner = data.get('data') or data
        if isinstance(inner, dict):
            return inner.get('list', []) or inner.get('records', [])
        return []

    def fetch_page(self, pool_type: str, end_id: str = '0') -> list[dict]:
        """抓取單頁，回傳紀錄列表。"""
        data = self._request_with_retry(pool_type, end_id)
        return self._extract_list(data)

    def fetch_all(
        self,
        pool_type: str,
        notify: Optional[Callable[[str], None]] = None,
    ) -> list[dict]:
        """
        全量抓取指定池所有紀錄。
        分頁遊標：使用最後一筆的 id（end_id），直到回傳空列表。
        速率限制：每 PAGINATION_THRESHOLD 頁暫停 PAGINATION_SLEEP_MS ms。
        參考 HoYo.Gacha scraper.rs scrape_with()。
        """
        all_records: list[dict] = []
        end_id = '0'
        page = 0

        while True:
            page += 1

            # 速率限制：每 5 頁暫停 500ms
            if page > 1 and (page - 1) % PAGINATION_THRESHOLD == 0:
                if notify:
                    notify(f'[{pool_type}] 暫停 {PAGINATION_SLEEP_MS}ms...')
                time.sleep(PAGINATION_SLEEP_MS / 1000)

            if notify:
                notify(f'[{pool_type}] 第 {page} 頁（end_id={end_id}）')

            records = self.fetch_page(pool_type, end_id)
            if not records:
                break

            all_records.extend(records)

            # 取最後一筆的 id 作為下一頁遊標
            last = records[-1]
            new_end_id = str(last.get('id') or last.get('recordId') or last.get('seqId') or '')
            if not new_end_id or new_end_id == end_id:
                break
            end_id = new_end_id

        if notify:
            notify(f'[{pool_type}] 完成，共 {len(all_records)} 筆')
        return all_records

    def fetch_incremental(
        self,
        pool_type: str,
        last_end_id: str,
        notify: Optional[Callable[[str], None]] = None,
    ) -> list[dict]:
        """
        增量抓取：只抓比 last_end_id 更新的紀錄。
        遇到 id <= last_end_id 即停止。
        參考 HoYo.Gacha scraper.rs 的 last_end_id 過濾邏輯。
        """
        new_records: list[dict] = []
        end_id = '0'
        page = 0

        while True:
            page += 1

            if page > 1 and (page - 1) % PAGINATION_THRESHOLD == 0:
                time.sleep(PAGINATION_SLEEP_MS / 1000)

            records = self.fetch_page(pool_type, end_id)
            if not records:
                break

            should_stop = False
            for r in records:
                rid = str(r.get('id') or r.get('recordId') or r.get('seqId') or '')
                if rid and rid <= last_end_id:
                    should_stop = True
                    break
                new_records.append(r)

            if should_stop:
                break

            last = records[-1]
            new_end_id = str(last.get('id') or last.get('recordId') or last.get('seqId') or '')
            if not new_end_id or new_end_id == end_id:
                break
            end_id = new_end_id

        return new_records
