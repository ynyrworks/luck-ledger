//! UP 判定。
//!
//! - 原神、星鐵、絕區零：依卡池類型與時間範圍比對 UP 名單。判定方式與名單資料來自
//!   lgou2w/HoYo.Gacha（MIT / Apache-2.0，見 THIRD_PARTY.md）。名單優先唯讀讀取
//!   %LOCALAPPDATA%\com.lgou2w.hoyo.gacha.v1\GachaMetadata\LatestV2.json，失敗才用內嵌快照。
//! - 終末地：bhaoo/ArkMetaData 卡池表的內嵌快照（卡池 ID → UP 6★）。快照沒有的卡池為未知。

use crate::record::Record;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

const METADATA_SNAPSHOT: &str = include_str!("../data/metadata_snapshot.json");
const ENDFIELD_POOLS: &str = include_str!("../data/endfield_pools.json");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UpInfo {
    /// 查得到 banner 且時間有效；false 時 up 無意義
    pub known: bool,
    pub up: bool,
    /// 該卡池類型是否有任何 UP 名單
    pub has_up: bool,
}

#[derive(Clone, Debug, Default)]
pub struct UpResult {
    pub info: UpInfo,
    pub version: String,
}

// ── HoYo ──

#[derive(Clone, Debug)]
pub struct UpBanner {
    pub gacha_type: i32,
    pub start: i64,
    pub end: i64,
    pub up_golden: Vec<i64>,
    pub version: String,
}

pub type UpBook = HashMap<i32, Vec<UpBanner>>;

#[derive(Deserialize)]
struct RawBanner {
    #[serde(rename = "GachaType")]
    gacha_type: i32,
    #[serde(rename = "StartTime")]
    start: String,
    #[serde(rename = "EndTime")]
    end: String,
    #[serde(rename = "UpGolden", default)]
    up_golden: Vec<i64>,
    #[serde(rename = "Version", default)]
    version: Option<String>,
}

#[derive(Deserialize)]
struct RawEntry {
    #[serde(rename = "Business")]
    business: i32,
    #[serde(rename = "Banners", default)]
    banners: Vec<RawBanner>,
}

pub fn parse_up_book(data: &str) -> Result<UpBook, String> {
    let entries: Vec<RawEntry> = serde_json::from_str(data).map_err(|e| e.to_string())?;
    let mut book = UpBook::new();
    for e in entries {
        for b in e.banners {
            let st = chrono::DateTime::parse_from_rfc3339(&b.start).map_err(|e| e.to_string())?;
            let en = chrono::DateTime::parse_from_rfc3339(&b.end).map_err(|e| e.to_string())?;
            book.entry(e.business).or_default().push(UpBanner {
                gacha_type: b.gacha_type,
                start: st.timestamp_millis(),
                end: en.timestamp_millis(),
                up_golden: b.up_golden,
                version: b.version.unwrap_or_default(),
            });
        }
    }
    Ok(book)
}

fn metadata_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(std::path::PathBuf::from(base).join("com.lgou2w.hoyo.gacha.v1").join("GachaMetadata").join("LatestV2.json"))
}

pub fn load_up_book(path: Option<&std::path::Path>) -> UpBook {
    if let Some(p) = path {
        if let Ok(data) = std::fs::read_to_string(p) {
            if let Ok(book) = parse_up_book(&data) {
                return book;
            }
        }
    }
    parse_up_book(METADATA_SNAPSHOT).unwrap_or_default()
}

pub fn the_up_book() -> &'static UpBook {
    static BOOK: OnceLock<UpBook> = OnceLock::new();
    BOOK.get_or_init(|| load_up_book(metadata_path().as_deref()))
}

pub fn hoyo_resolve(book: &UpBook, business: i32, r: &Record) -> UpResult {
    let mut out = UpResult::default();
    let Some(banners) = book.get(&business) else { return out };
    // 原神的 400 寫入時併進 301，原本的類型在 pool_id
    let src = if business == 0 && !r.pool_id.is_empty() { &r.pool_id } else { &r.pool_type };
    let Ok(nt) = src.parse::<i32>() else { return out };
    let mut found: Option<&UpBanner> = None;
    for b in banners {
        if b.gacha_type != nt {
            continue;
        }
        if !b.up_golden.is_empty() {
            out.info.has_up = true;
        }
        if found.is_none() && r.time_ms > 0 && b.start <= r.time_ms && r.time_ms <= b.end {
            found = Some(b);
        }
    }
    let Some(f) = found else { return out };
    out.info.known = true;
    out.version = f.version.clone();
    out.info.up = f.up_golden.iter().any(|id| id.to_string() == r.item_id);
    out
}

// ── 終末地 ──

#[derive(Deserialize, Default)]
pub struct EndfieldBook {
    pub source: String,
    pub date: String,
    pub pools: HashMap<String, String>,
}

pub fn the_endfield_book() -> &'static EndfieldBook {
    static BOOK: OnceLock<EndfieldBook> = OnceLock::new();
    BOOK.get_or_init(|| serde_json::from_str(ENDFIELD_POOLS).unwrap_or_default())
}

pub fn endfield_up_type(pool_type: &str) -> bool {
    matches!(
        pool_type,
        "E_CharacterGachaPoolType_Special"
            | "E_CharacterGachaPoolType_Rerun"
            | "E_CharacterGachaPoolType_Joint"
            | "weapon_special"
            | "weapon_rerun"
            | "weapon_constant"
    )
}

pub fn endfield_resolve(r: &Record) -> UpResult {
    let mut out = UpResult::default();
    out.info.has_up = endfield_up_type(&r.pool_type);
    if !out.info.has_up || r.pool_id.is_empty() {
        return out;
    }
    match the_endfield_book().pools.get(&r.pool_id) {
        Some(up) if !up.is_empty() => {
            out.info.known = true;
            out.info.up = &r.item_id == up;
        }
        _ => {}
    }
    out
}

/// 角色卡池有「單一卡池 120 抽內必得 UP」：保證出的 UP 不計入不歪率。
pub fn endfield_forced_up(pool_type: &str) -> bool {
    pool_type.starts_with("E_CharacterGachaPoolType_")
}

/// 依遊戲取 UP 判定；None 表示該遊戲沒有 UP 判定。
pub fn resolve(game: &str, r: &Record) -> Option<UpResult> {
    match crate::games::game_of(game)?.up {
        crate::games::UpKind::None => None,
        crate::games::UpKind::Endfield => Some(endfield_resolve(r)),
        crate::games::UpKind::Hoyo(b) => Some(hoyo_resolve(the_up_book(), b, r)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_parses() {
        let b = parse_up_book(METADATA_SNAPSHOT).unwrap();
        assert!(b.get(&1).map(|v| v.len()).unwrap_or(0) > 10);
        assert!(b.get(&2).map(|v| v.len()).unwrap_or(0) > 10);
        assert!(b.get(&0).map(|v| v.len()).unwrap_or(0) > 10, "快照要含原神");
        assert!(!the_endfield_book().pools.is_empty());
    }

    #[test]
    fn genshin_second_banner_uses_original_type() {
        // 以快照裡任一期 400 卡池驗證：判定看的是 pool_id 記下的原本類型
        let b = parse_up_book(METADATA_SNAPSHOT).unwrap();
        let ban = b[&0].iter().find(|x| x.gacha_type == 400 && !x.up_golden.is_empty()).unwrap();
        let r = Record { pool_type: "301".into(), pool_id: "400".into(), item_id: ban.up_golden[0].to_string(), time_ms: ban.start + 1000, ..Default::default() };
        let u = hoyo_resolve(&b, 0, &r);
        assert!(u.info.known && u.info.up);
        // 同一筆若被當成 301，就要看 301 的名單（可能不同）
        let r301 = Record { pool_id: "301".into(), ..r.clone() };
        let u301 = hoyo_resolve(&b, 0, &r301);
        assert!(u301.info.known);
    }

    #[test]
    fn endfield_known_and_unknown() {
        let mut r = Record { pool_type: "E_CharacterGachaPoolType_Special".into(), pool_id: "special_1_0_1".into(), item_id: "chr_0016_laevat".into(), ..Default::default() };
        let u = endfield_resolve(&r);
        assert!(u.info.known && u.info.up && u.info.has_up);
        r.pool_id = "special_9_9_9".into();
        let u = endfield_resolve(&r);
        assert!(!u.info.known && u.info.has_up);
        r.pool_type = "E_CharacterGachaPoolType_Standard".into();
        assert!(!endfield_resolve(&r).info.has_up);
    }
}
