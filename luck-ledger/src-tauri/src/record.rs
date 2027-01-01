//! 正規化後的單筆抽卡紀錄（各遊戲共用），以及匯入前的通用列。

use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    /// accounts.game；空字串視為終末地
    pub game: String,
    pub category: String,
    /// 3 金、2 紫、1 藍，0 未知
    pub tier: i32,
    /// char | weapon
    pub kind: String,
    pub pool_type: String,
    pub pool_id: String,
    pub pool_name: String,
    pub seq_id: String,
    pub item_id: String,
    pub item_name: String,
    /// 顯示名稱換成繁中前的原始名稱（相同時為空）；搜尋時也比對它
    pub orig_name: String,
    pub item_type: String,
    pub rarity: i32,
    pub is_free: bool,
    pub is_new: bool,
    /// kind 以 gift 開頭的贈禮紀錄，不計入統計
    pub gift: bool,
    pub gacha_ts: String,
    /// 毫秒；0 表示未知
    pub time_ms: i64,
    pub raw: String,
    /// 資料庫 records.source（匯入來源，例如 silver-direct）；白銀之城判斷紀錄是否從第一抽開始時用
    pub source: String,
    /// item_type 是計算時依官方規則推定的（資料庫裡沒有標示）；見 silver_kind
    pub kind_inferred: bool,
}

/// 匯入前的通用列（尚未查登記表）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportRow {
    pub game: String,
    pub uid: String,
    pub native_type: String,
    pub pool_id: String,
    pub record_id: String,
    pub item_id: String,
    pub name: String,
    pub item_type: String,
    pub lang: String,
    pub time_raw: String,
    pub time_ms: i64,
    pub rank: i32,
    pub count: i32,
    pub raw: String,
}

/// 原始時間字串轉毫秒；空值或無法解析回傳 0（小於 1e11 視為秒）。
pub fn parse_time_ms(raw: &str) -> i64 {
    let raw = raw.trim();
    if raw.is_empty() {
        return 0;
    }
    match raw.parse::<i64>() {
        Ok(n) if n >= 0 => {
            if n < 100_000_000_000 {
                n * 1000
            } else {
                n
            }
        }
        _ => 0,
    }
}

pub fn jstr(m: &Value, k: &str) -> String {
    match m.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(f) = n.as_f64() {
                format!("{:.0}", f)
            } else {
                n.to_string()
            }
        }
        _ => String::new(),
    }
}

pub fn jnum(m: &Value, k: &str) -> i32 {
    match m.get(k) {
        Some(Value::Number(n)) => n.as_f64().map(|f| f as i32).unwrap_or(0),
        Some(Value::String(s)) => {
            // 與 Go 的 fmt.Sscanf("%d") 一致：取開頭的整數
            let t = s.trim_start();
            let mut end = 0;
            for (i, c) in t.char_indices() {
                if c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+')) {
                    end = i + c.len_utf8();
                } else {
                    break;
                }
            }
            t[..end].parse().unwrap_or(0)
        }
        _ => 0,
    }
}

pub fn jbool(m: &Value, k: &str) -> bool {
    match m.get(k) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Some(Value::String(s)) => s == "1" || s == "true",
        _ => false,
    }
}

/// 終末地 API 的單筆紀錄。
pub fn parse_endfield_record(kind: &str, pool_type: &str, raw: &str) -> Record {
    let m: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
    let mut r = Record {
        game: crate::games::GAME_ENDFIELD.into(),
        kind: kind.into(),
        pool_type: pool_type.into(),
        pool_id: jstr(&m, "poolId"),
        pool_name: jstr(&m, "poolName"),
        seq_id: jstr(&m, "seqId"),
        rarity: jnum(&m, "rarity"),
        is_free: jbool(&m, "isFree"),
        is_new: jbool(&m, "isNew"),
        gacha_ts: jstr(&m, "gachaTs"),
        raw: raw.into(),
        gift: jstr(&m, "kind").starts_with("gift"),
        ..Default::default()
    };
    if kind == "char" {
        r.item_id = jstr(&m, "charId");
        r.item_name = jstr(&m, "charName");
    } else {
        r.item_id = jstr(&m, "weaponId");
        r.item_name = jstr(&m, "weaponName");
        if r.pool_type.is_empty() {
            r.pool_type = crate::endfield::weapon_pool_type(&r.pool_id, &jstr(&m, "poolType"));
        }
    }
    if r.item_name.is_empty() {
        r.item_name = jstr(&m, "nameText");
    }
    r.category = crate::games::endfield_category_of(&r.kind, &r.pool_type);
    r.tier = crate::games::endfield_tier_of(r.rarity);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_parse() {
        assert_eq!(parse_time_ms("1700000000"), 1_700_000_000_000);
        assert_eq!(parse_time_ms("1700000000123"), 1_700_000_000_123);
        assert_eq!(parse_time_ms(""), 0);
        assert_eq!(parse_time_ms("abc"), 0);
    }

    #[test]
    fn endfield_record() {
        let r = parse_endfield_record("char", "E_CharacterGachaPoolType_Special",
            r#"{"poolId":"special_1_0_1","charId":"c1","charName":"甲","rarity":6,"isFree":false,"isNew":true,"gachaTs":"1700000000000","seqId":"12"}"#);
        assert_eq!(r.tier, 3);
        assert_eq!(r.category, "special");
        assert_eq!(r.seq_id, "12");
        assert!(r.is_new);
        let w = parse_endfield_record("weapon", "", r#"{"poolId":"weponbox_1_0_1","weaponId":"w","weaponName":"乙","rarity":"5","seqId":3}"#);
        assert_eq!(w.pool_type, "weapon_special");
        assert_eq!(w.seq_id, "3");
        assert_eq!(w.rarity, 5);
    }
}
