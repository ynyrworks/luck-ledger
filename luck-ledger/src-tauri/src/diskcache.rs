//! Chromium blockfile 磁碟快取讀取（只讀、只在記憶體處理，不複製或寫入任何檔案）。
//!
//! 移植自 HoYo.Gacha（https://github.com/lgou2w/HoYo.Gacha，提交 f4ba50817a098eec6295a0ed2c4006f9e4b6017f）
//! 的 crates/diskcache/src/{addr,block_file,entry_store,index_file,key_collector}.rs，
//! 原始碼採 MIT / Apache-2.0 授權，聲明見 THIRD_PARTY.md。經由 Go 版轉寫，
//! 與原版差異：所有讀取都做長度與邊界檢查；沿 hash 鏈走訪並偵測循環；壞資料回傳錯誤，不 panic。

use std::collections::HashSet;
use std::path::Path;

const INDEX_MAGIC: u32 = 0xC103CAC3;
const INDEX_V20: u32 = 0x20000;
const INDEX_V21: u32 = 0x20001;
const INDEX_HEADER: usize = 368;
const BLOCK_MAGIC: u32 = 0xC104CAC3;
const BLOCK_V20: u32 = 0x20000;
const BLOCK_HEADER: usize = 8192;
const ENTRY_SIZE: usize = 256;
const ENTRY_KEY_OFF: usize = 96;
const ENTRY_BLOCK_KEY: usize = ENTRY_SIZE - ENTRY_KEY_OFF;
const MAX_FILE: u64 = 1 << 30;
const MAX_TABLE: i32 = 1 << 24;
const MAX_KEY: i32 = 1 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Addr(pub u32);

impl Addr {
    fn initialized(self) -> bool {
        self.0 & 0x8000_0000 != 0
    }
    fn file_type(self) -> u32 {
        (self.0 & 0x7000_0000) >> 28
    }
    fn is_block_file(self) -> bool {
        self.0 & 0x7000_0000 != 0
    }
    fn file_number(self) -> u32 {
        if !self.is_block_file() {
            self.0 & 0x0FFF_FFFF
        } else {
            (self.0 & 0x00FF_0000) >> 16
        }
    }
    fn start_block(self) -> u32 {
        self.0 & 0x0000_FFFF
    }
    fn num_blocks(self) -> u32 {
        ((self.0 & 0x0300_0000) >> 24) + 1
    }
    fn block_size(self) -> u32 {
        match self.file_type() {
            1 => 36,
            2 => 256,
            3 => 1024,
            4 => 4096,
            5 => 8,
            6 => 104,
            7 => 48,
            _ => 0,
        }
    }
}

pub struct BlockFile {
    this_file: i16,
    data: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct CacheKey {
    pub key: String,
    pub timestamp: i64,
    pub long_key: bool,
}

fn le32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn read_cache_file(p: &Path) -> Result<Vec<u8>, String> {
    let name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let st = std::fs::metadata(p).map_err(|_| format!("找不到快取檔 {name}"))?;
    if st.is_dir() {
        return Err(format!("快取檔 {name} 是資料夾"));
    }
    if st.len() > MAX_FILE {
        return Err(format!("快取檔 {name} 過大（{} 位元組），已略過", st.len()));
    }
    std::fs::read(p).map_err(|_| format!("無法讀取快取檔 {name}（遊戲可能正在使用，請關閉遊戲後重試）"))
}

pub fn parse_index(b: &[u8]) -> Result<Vec<Addr>, String> {
    if b.len() < INDEX_HEADER {
        return Err("index 檔過短，不是有效的快取索引".into());
    }
    let m = le32(b, 0);
    if m != INDEX_MAGIC {
        return Err(format!("index 檔的 magic 不符（0x{m:X}），不是 Chromium 快取索引"));
    }
    let v = le32(b, 4);
    if v != INDEX_V20 && v != INDEX_V21 {
        return Err(format!("不支援的 index 版本 0x{v:X}（只支援 2.x）"));
    }
    let len = le32(b, 28) as i32;
    if !(0..=MAX_TABLE).contains(&len) {
        return Err(format!("index 檔的表格長度不合理（{len}）"));
    }
    let need = INDEX_HEADER as u64 + 4 * len as u64;
    if (b.len() as u64) < need {
        return Err("index 檔被截斷，表格不完整".into());
    }
    Ok((0..len as usize).map(|i| Addr(le32(b, INDEX_HEADER + 4 * i))).filter(|a| a.initialized()).collect())
}

pub fn parse_block(b: Vec<u8>, name: &str) -> Result<BlockFile, String> {
    if b.len() < BLOCK_HEADER {
        return Err(format!("{name} 檔過短，不是有效的快取區塊檔"));
    }
    let m = le32(&b, 0);
    if m != BLOCK_MAGIC {
        return Err(format!("{name} 檔的 magic 不符（0x{m:X}），不是 Chromium 快取區塊檔"));
    }
    let v = le32(&b, 4);
    if v != BLOCK_V20 {
        return Err(format!("不支援的 {name} 版本 0x{v:X}（只支援 2.0）"));
    }
    let this_file = i16::from_le_bytes([b[8], b[9]]);
    Ok(BlockFile { this_file, data: b[BLOCK_HEADER..].to_vec() })
}

impl BlockFile {
    fn read(&self, a: Addr) -> Result<&[u8], String> {
        if !a.initialized() {
            return Err("快取位址未初始化".into());
        }
        if !a.is_block_file() {
            return Err("快取位址不是區塊檔".into());
        }
        if a.file_number() as i64 != self.this_file as i64 {
            return Err(format!("快取位址的檔案編號（{}）與區塊檔（{}）不符", a.file_number(), self.this_file));
        }
        let bs = a.block_size() as u64;
        if bs == 0 {
            return Err("快取位址的區塊大小無效".into());
        }
        let off = a.start_block() as u64 * bs;
        let end = off + bs * a.num_blocks() as u64;
        if end > self.data.len() as u64 {
            return Err("快取位址超出檔案範圍（檔案可能被截斷或已損毀）".into());
        }
        Ok(&self.data[off as usize..end as usize])
    }
}

/// 列舉快取資料夾的 entry key；long_only 時只回傳存在 data_2 的長 key（抽卡網址一定是長 key）。
pub fn list_cache_keys(dir: &Path, long_only: bool) -> Result<Vec<CacheKey>, String> {
    let table = parse_index(&read_cache_file(&dir.join("index"))?)?;
    let d1 = parse_block(read_cache_file(&dir.join("data_1"))?, "data_1")?;
    let d2 = parse_block(read_cache_file(&dir.join("data_2"))?, "data_2")?;
    collect_keys(&table, &d1, &d2, long_only)
}

pub fn collect_keys(table: &[Addr], d1: &BlockFile, d2: &BlockFile, long_only: bool) -> Result<Vec<CacheKey>, String> {
    let mut out = vec![];
    let mut visited = HashSet::new();
    for head in table {
        let mut addr = *head;
        while addr.initialized() {
            if !visited.insert(addr) {
                return Err("快取索引的鏈結出現循環，檔案已損毀".into());
            }
            let ent = d1.read(addr).map_err(|e| format!("讀取快取 entry 失敗：{e}"))?;
            if ent.len() < ENTRY_SIZE {
                return Err("快取 entry 長度不足，檔案已損毀".into());
            }
            let next = Addr(le32(ent, 4));
            let creation = u64::from_le_bytes(ent[24..32].try_into().unwrap());
            let key_len = le32(ent, 32) as i32;
            let long_addr = Addr(le32(ent, 36));
            if !(0..=MAX_KEY).contains(&key_len) {
                return Err(format!("快取 entry 的 key 長度不合理（{key_len}）"));
            }
            let is_long = long_addr.initialized();
            let key: String;
            if is_long {
                if long_addr.is_block_file() && long_addr.file_number() as i64 == d2.this_file as i64 {
                    let kd = d2.read(long_addr).map_err(|e| format!("讀取長 key 失敗：{e}"))?;
                    if key_len as usize > kd.len() {
                        return Err("長 key 長度超過所在區塊，檔案已損毀".into());
                    }
                    key = String::from_utf8_lossy(&kd[..key_len as usize]).into_owned();
                } else {
                    addr = next;
                    continue;
                }
            } else if !long_only {
                let n = (key_len as usize).min(ENTRY_BLOCK_KEY);
                key = String::from_utf8_lossy(&ent[ENTRY_KEY_OFF..ENTRY_KEY_OFF + n]).into_owned();
            } else {
                addr = next;
                continue;
            }
            out.push(CacheKey { key, timestamp: chromium_to_unix(creation), long_key: is_long });
            addr = next;
        }
    }
    Ok(out)
}

/// Chromium 時間（1601-01-01 起算的微秒）→ Unix 秒；超出範圍回傳 0。
pub fn chromium_to_unix(us: u64) -> i64 {
    let sec = us / 1_000_000;
    const DIFF: u64 = 11_644_473_600;
    if !(DIFF..=DIFF + (1u64 << 40)).contains(&sec) {
        return 0;
    }
    (sec - DIFF) as i64
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// 合成一份最小快取（index + data_1 + data_2），每個 key 一個 entry。
    pub fn synth_cache(dir: &Path, keys: &[(&str, u64)]) {
        let mut index = vec![0u8; INDEX_HEADER + 4 * keys.len().max(1)];
        index[0..4].copy_from_slice(&INDEX_MAGIC.to_le_bytes());
        index[4..8].copy_from_slice(&INDEX_V21.to_le_bytes());
        index[28..32].copy_from_slice(&(keys.len().max(1) as u32).to_le_bytes());
        let mut d1 = vec![0u8; BLOCK_HEADER + ENTRY_SIZE * keys.len()];
        d1[0..4].copy_from_slice(&BLOCK_MAGIC.to_le_bytes());
        d1[4..8].copy_from_slice(&BLOCK_V20.to_le_bytes());
        d1[8..10].copy_from_slice(&1i16.to_le_bytes());
        // data_2：每個長 key 用 4 個 1024 區塊（type 3）
        let mut d2 = vec![0u8; BLOCK_HEADER + 4096 * keys.len()];
        d2[0..4].copy_from_slice(&BLOCK_MAGIC.to_le_bytes());
        d2[4..8].copy_from_slice(&BLOCK_V20.to_le_bytes());
        d2[8..10].copy_from_slice(&2i16.to_le_bytes());
        for (i, (k, created)) in keys.iter().enumerate() {
            // entry 位址：初始化、type 2（256）、檔案 1、起始區塊 i
            let a = 0x8000_0000u32 | (2 << 28) | (1 << 16) | i as u32;
            index[INDEX_HEADER + 4 * i..INDEX_HEADER + 4 * i + 4].copy_from_slice(&a.to_le_bytes());
            let e = BLOCK_HEADER + ENTRY_SIZE * i;
            d1[e + 24..e + 32].copy_from_slice(&created.to_le_bytes());
            d1[e + 32..e + 36].copy_from_slice(&(k.len() as u32).to_le_bytes());
            // 長 key 位址：type 3（1024）、檔案 2、4 個區塊、起始 i*4
            let la = 0x8000_0000u32 | (3 << 28) | (3 << 24) | (2 << 16) | (i as u32 * 4);
            d1[e + 36..e + 40].copy_from_slice(&la.to_le_bytes());
            let off = BLOCK_HEADER + 4096 * i;
            d2[off..off + k.len()].copy_from_slice(k.as_bytes());
        }
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("index"), index).unwrap();
        std::fs::write(dir.join("data_1"), d1).unwrap();
        std::fs::write(dir.join("data_2"), d2).unwrap();
    }

    #[test]
    fn reads_synthetic_cache_and_rejects_garbage() {
        let dir = tempfile::tempdir().unwrap();
        let created = (11_644_473_600u64 + 1_700_000_000) * 1_000_000;
        synth_cache(dir.path(), &[("1/0/https://a.example/x?y=1", created)]);
        let keys = list_cache_keys(dir.path(), true).unwrap();
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].timestamp, 1_700_000_000);
        assert!(keys[0].key.ends_with("y=1"));
        assert!(parse_index(&[0u8; 10]).is_err());
        assert!(parse_index(&vec![0u8; 400]).is_err());
    }
}
