//! 白銀之城：沒有標示限定與否的五星，在計算時依官方規則判斷（不改寫資料庫，已匯入的紀錄也適用）。
//!
//! 官方紀錄頁的五星分 level 3（一般）與 level 4（限定）。限時池讀進來的 level 3 五星沒有標示，
//! 過去一律當「不明」並把觀察期間切斷。官方規則（公告 id=375「工作室信箋」、id=255 限時劇目、id=291 限時獨白）：
//! 限時池的五星只有「當期限定」和「常駐」兩種；2027-01-04 11:59:59（伺服器時間）前，
//! 唯一的當期限定是限時劇目的灰姑娘、限時獨白的石中流火之謎，兩者都不會加入常駐池。
//!
//! 只在有依據時才改判，依序：
//!   1. 限時劇目：名稱對到常駐五星角色 → 非限定。
//!   2. 名稱對到第一期的當期限定，而且時間在第一期內 → 限定。
//!   3. 同一個卡池裡，已有名稱可確認的當期限定被官方標成限定（證明 level 4 的標示有效），
//!      同池其他官方來源、沒標示的五星 → 非限定。
//!   4. 都不符合：維持不明，觀察期間照舊在這裡切段。

use crate::games::GAME_SILVER;
use crate::rating::SILVER_OFFICIAL_SOURCES;
use crate::record::Record;
use std::borrow::Cow;
use std::collections::HashSet;

/// 限時劇目裡可能出現的常駐五星角色（固定劇目）。
/// 來源：雷可司・督察、馨西亞二世・千金、庫拉蒂・騎士見官網公告 id=63（2026-07-23 測試期「固定劇目」角色）；
/// 汀思黎・優等生、摩戈・守墓人是主人提供的常駐名單（官網公告沒有找到這兩位的常駐說明）。
/// 編號對應 icons::SILVER_ROLES。
pub const SILVER_STANDARD_ROLES: [&str; 5] = ["role10", "role9", "role20", "role5", "role15"];

/// 第一期當期限定：(卡池, 穩定識別)。灰姑娘（公告 id=255）、石中流火之謎（公告 id=291）。
pub const SILVER_PERIOD1_LIMITED: [(&str, &str); 2] = [("limited", "role4"), ("motive", "motive-burning-stone")];

/// 第一期結束：2027-01-04 11:59:59.999（伺服器時間；官方紀錄的時間照伺服器時間存成 UTC 毫秒）。
pub fn period1_end_ms() -> i64 {
    chrono::NaiveDate::from_ymd_opt(2027, 1, 4).and_then(|d| d.and_hms_milli_opt(11, 59, 59, 999)).map(|t| t.and_utc().timestamp_millis()).unwrap_or(0)
}

/// 紀錄的穩定識別（role<N>、motive-<代號>）：先看資料庫讀出時已對好的 item_id，再用原名或顯示名查對照表。
fn silver_id(r: &Record) -> Option<String> {
    if r.item_id.starts_with("role") || r.item_id.starts_with("motive-") {
        return Some(r.item_id.clone());
    }
    [&r.orig_name, &r.item_name].into_iter().find_map(|n| crate::silver_names::resolve(n)).map(|(id, _)| id.to_string())
}

/// 這一筆是不是第一期內、名稱可確認的當期限定。
fn period1_limited(r: &Record, end: i64) -> bool {
    r.time_ms > 0 && r.time_ms <= end && silver_id(r).is_some_and(|id| SILVER_PERIOD1_LIMITED.iter().any(|(p, l)| *p == r.pool_type && *l == id))
}

/// 名稱是任何一期已知的當期限定（不論時間）。第 3 條規則不會把這些判成非限定。
fn known_limited(r: &Record) -> bool {
    silver_id(r).is_some_and(|id| SILVER_PERIOD1_LIMITED.iter().any(|(p, l)| *p == r.pool_type && *l == id))
}

fn is_official(r: &Record) -> bool {
    SILVER_OFFICIAL_SOURCES.contains(&r.source.as_str())
}

/// 需要判斷的紀錄：白銀之城、限時池（限時劇目、限時獨白）、五星、沒標示。
fn candidate(r: &Record) -> bool {
    r.game == GAME_SILVER && r.tier == 3 && r.item_type.is_empty() && matches!(r.pool_type.as_str(), "limited" | "motive")
}

/// 依規則補上限定（f）／非限定（o），改判的紀錄 kind_inferred = true。沒有需要改的就不複製。
pub fn infer(recs: &[Record]) -> Cow<'_, [Record]> {
    if !recs.iter().any(candidate) {
        return Cow::Borrowed(recs);
    }
    let end = period1_end_ms();
    // 第 3 條的依據：有名稱可確認的當期限定被官方標成限定的卡池
    let proven: HashSet<&str> = recs
        .iter()
        .filter(|r| r.game == GAME_SILVER && r.tier == 3 && r.item_type == "f" && is_official(r) && period1_limited(r, end))
        .map(|r| r.pool_type.as_str())
        .collect();
    let mut out = recs.to_vec();
    for r in out.iter_mut().filter(|r| candidate(r)) {
        let kind = if r.pool_type == "limited" && silver_id(r).is_some_and(|id| SILVER_STANDARD_ROLES.contains(&id.as_str())) {
            "o"
        } else if period1_limited(r, end) {
            "f"
        } else if is_official(r) && proven.contains(r.pool_type.as_str()) && !known_limited(r) {
            "o"
        } else {
            continue;
        };
        r.item_type = kind.into();
        r.kind_inferred = true;
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(pool: &str, name: &str, kind: &str, time_ms: i64, source: &str) -> Record {
        Record { game: GAME_SILVER.into(), pool_type: pool.into(), tier: 3, item_name: name.into(), item_type: kind.into(), time_ms, source: source.into(), ..Default::default() }
    }
    fn dec(d: u32, h: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(2026, 12, d).unwrap().and_hms_opt(h, 0, 0).unwrap().and_utc().timestamp_millis()
    }
    fn kinds(v: &[Record]) -> Vec<(&str, bool)> {
        v.iter().map(|r| (r.item_type.as_str(), r.kind_inferred)).collect()
    }

    #[test]
    fn standard_names_are_off_banner_in_both_languages() {
        let v = vec![rec("limited", "Rex", "", dec(20, 0), "silver-manual"), rec("limited", "雷可司・督察", "", dec(20, 1), "silver-import"), rec("limited", "Morgane (Gravekeeper)", "", dec(20, 2), "silver-direct")];
        assert_eq!(kinds(&infer(&v)), vec![("o", true), ("o", true), ("o", true)]);
        // 固定劇目裡的同一個角色不用判斷
        let s = vec![rec("standard", "Rex", "", dec(20, 0), "silver-direct")];
        assert!(matches!(infer(&s), Cow::Borrowed(_)));
    }

    #[test]
    fn period1_limited_only_inside_the_period() {
        let after = period1_end_ms() + 1000;
        let v = vec![
            rec("limited", "Cinderella", "", dec(20, 0), "silver-direct"),
            rec("limited", "灰姑娘", "", after, "silver-direct"),
            rec("motive", "The Burning Stone Mystery", "", dec(20, 0), "silver-direct"),
            rec("limited", "Cinderella", "", 0, "silver-direct"),
        ];
        assert_eq!(kinds(&infer(&v)), vec![("f", true), ("", false), ("f", true), ("", false)]);
    }

    #[test]
    fn proven_pool_marks_other_official_unlabeled_as_off() {
        let v = vec![
            rec("limited", "Cinderella", "f", dec(19, 0), "silver-direct"),
            rec("limited", "Red Rose", "", dec(20, 0), "silver-direct"),
            rec("limited", "Red Rose", "", dec(20, 1), "silver-manual"),
            rec("motive", "The Office Mystery", "", dec(20, 2), "silver-direct"),
            rec("limited", "Cinderella", "", period1_end_ms() + 1000, "silver-direct"),
        ];
        // 限時劇目有依據：官方來源的紅薔薇 → 非限定；CSV 來源不判；限時獨白沒有依據不判；第一期後的灰姑娘不判成非限定
        assert_eq!(kinds(&infer(&v)), vec![("f", false), ("o", true), ("", false), ("", false), ("", false)]);
        // 依據本身要是官方來源
        let w = vec![rec("limited", "Cinderella", "f", dec(19, 0), "silver-manual"), rec("limited", "Red Rose", "", dec(20, 0), "silver-direct")];
        assert_eq!(kinds(&infer(&w)), vec![("f", false), ("", false)]);
    }

    #[test]
    fn unknown_name_stays_unknown() {
        let v = vec![rec("limited", "Someone New", "", dec(20, 0), "silver-direct")];
        assert_eq!(kinds(&infer(&v)), vec![("", false)]);
    }
}
