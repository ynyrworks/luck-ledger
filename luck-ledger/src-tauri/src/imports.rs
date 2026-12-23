//! UIGF v4 與 HoYo.Gacha 資料庫匯入、CSV 匯出（行為對齊 Go 版 import_uigf.go / import_hoyo.go / exportCSV）。
//! 匯入一律先完整解析驗證，通過後才在單一交易內寫入；HoYo 資料庫只讀複本，原檔不會被開啟。

use crate::db::{ImportResult, Store};
use crate::games::{game_of, pool_type_name, GAME_ENDFIELD, GAME_GENSHIN, GAME_HSR, GAME_NTE, GAME_PROMILIA, GAME_SILVER, GAME_ZZZ};
use crate::hoyo::genshin_fix;
use crate::migrate::ReadOnlyCopy;
use crate::record::ImportRow;
use chrono::{DateTime, FixedOffset, NaiveDateTime};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn flex(v: &Value) -> Result<String, ()> {
    match v {
        Value::Null => Ok(String::new()),
        Value::String(s) => Ok(s.trim().to_string()),
        Value::Number(n) => Ok(n.to_string()),
        _ => Err(()),
    }
}

/// 解析 UIGF v4；任何錯誤都回傳繁中訊息且不產生任何列。回傳 (列, 略過的區塊筆數)。
pub fn parse_uigf(data: &[u8]) -> Result<(Vec<ImportRow>, BTreeMap<String, i64>), String> {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let f: Value = serde_json::from_slice(data).map_err(|e| format!("UIGF 檔案格式錯誤：{e}"))?;
    if !f.is_object() {
        return Err("UIGF 檔案格式錯誤：不是 JSON 物件".into());
    }
    let v = flex(&f["info"]["version"]).map_err(|_| "UIGF 檔案格式錯誤：info.version 不是字串".to_string())?;
    if v.is_empty() {
        return Err("UIGF 檔案缺少 info.version".into());
    }
    if v != "v4" && !v.starts_with("v4.") {
        return Err(format!("不支援的 UIGF 版本：{v}（只接受 v4.x）"));
    }
    let mut skipped = BTreeMap::new();
    // 千星奇域（hk4e_ugc）是另一套卡池，還沒支援
    {
        let name = "hk4e_ugc";
        if let Some(bs) = f[name].as_array() {
            let n: i64 = bs.iter().map(|b| b["list"].as_array().map(|l| l.len() as i64).unwrap_or(0)).sum();
            if n > 0 || !bs.is_empty() {
                *skipped.entry(name.to_string()).or_default() += n;
            }
        }
    }
    let mut out = vec![];
    for (sec, game) in [("hk4e", GAME_GENSHIN), ("nap", GAME_ZZZ), ("hkrpg", GAME_HSR)] {
        let blocks = match &f[sec] {
            Value::Null => continue,
            Value::Array(a) => a,
            _ => return Err(format!("UIGF 檔案格式錯誤：{sec} 不是陣列")),
        };
        for (bi, b) in blocks.iter().enumerate() {
            let bi = bi + 1;
            let uid = flex(&b["uid"]).map_err(|_| format!("UIGF 檔案格式錯誤：{sec} 區塊 {bi} 的 uid 不是字串或數字"))?;
            if uid.is_empty() {
                return Err(format!("{sec} 區塊 {bi} 缺少 uid"));
            }
            let tzs = flex(&b["timezone"]).map_err(|_| format!("{sec} 區塊 {bi} 的 timezone 不是數字"))?;
            let tz: f64 = if tzs.is_empty() { 0.0 } else { tzs.parse().map_err(|_| format!("{sec} 區塊 {bi} 的 timezone 不是數字：{tzs}"))? };
            let off = FixedOffset::east_opt((tz * 3600.0) as i32).ok_or_else(|| format!("{sec} 區塊 {bi} 的 timezone 不是數字：{tzs}"))?;
            let lang = flex(&b["lang"]).unwrap_or_default();
            let list = match &b["list"] {
                Value::Null => continue,
                Value::Array(a) => a,
                _ => return Err(format!("UIGF 檔案格式錯誤：{sec} 區塊 {bi} 的 list 不是陣列")),
            };
            for (i, it) in list.iter().enumerate() {
                let i = i + 1;
                if !it.is_object() {
                    return Err(format!("{sec} 區塊 {bi} 第 {i} 筆格式錯誤：不是物件"));
                }
                let g = |k: &str| flex(&it[k]).map_err(|_| format!("{sec} 區塊 {bi} 第 {i} 筆格式錯誤：欄位不是字串或數字"));
                let (id, gt, rank_s) = (g("id")?, g("gacha_type")?, g("rank_type")?);
                if id.is_empty() || gt.is_empty() || rank_s.is_empty() {
                    return Err(format!("{sec} 區塊 {bi} 第 {i} 筆缺少必要欄位（id、gacha_type、rank_type）"));
                }
                let rank: i32 = rank_s.parse().map_err(|_| format!("{sec} 區塊 {bi} 第 {i} 筆的 rank_type 不是整數：{rank_s}"))?;
                let cs = g("count")?;
                let count: i32 = if cs.is_empty() { 1 } else { cs.parse().map_err(|_| format!("{sec} 區塊 {bi} 第 {i} 筆的 count 不是整數：{cs}"))? };
                let t = g("time")?;
                let mut ms = 0;
                if !t.is_empty() {
                    let nd = NaiveDateTime::parse_from_str(&t, "%Y-%m-%d %H:%M:%S").map_err(|_| format!("{sec} 區塊 {bi} 第 {i} 筆的 time 格式錯誤：{t}"))?;
                    ms = nd.and_local_timezone(off).single().map(|d| d.timestamp_millis()).unwrap_or(0);
                }
                out.push(genshin_fix(ImportRow { game: game.into(), uid: uid.clone(), native_type: gt, pool_id: g("gacha_id")?, record_id: id, item_id: g("item_id")?, name: g("name")?, item_type: g("item_type")?, lang: lang.clone(), time_raw: t, time_ms: ms, rank, count, raw: it.to_string() }));
            }
        }
    }
    Ok((out, skipped))
}

pub fn import_uigf(store: &Store, path: &Path) -> Result<ImportResult, String> {
    let data = std::fs::read(path).map_err(|_| "找不到或無法讀取 UIGF 檔案".to_string())?;
    if data.len() > 256 << 20 {
        return Err("UIGF 檔案過大".into());
    }
    let (rows, skipped) = parse_uigf(&data)?;
    let mut res = ImportResult { skipped, ..Default::default() };
    store.import_rows(&rows, "uigf", &mut res).map_err(|e| format!("寫入失敗，未寫入任何資料：{e}"))?;
    Ok(res)
}

pub fn default_hoyo_path() -> PathBuf {
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Downloads").join("HoYo.Gacha.v1.db")
}

fn hoyo_business(b: i64) -> Option<&'static str> {
    match b {
        0 => Some(GAME_GENSHIN),
        1 => Some(GAME_HSR),
        2 => Some(GAME_ZZZ),
        _ => None,
    }
}

/// 讀 HoYo.Gacha 資料庫複本（ReadOnlyCopy 會連同 -wal 複製到暫存資料夾，原檔不被開啟）。
pub fn read_hoyo(path: &Path) -> Result<(Vec<ImportRow>, BTreeMap<String, i64>), String> {
    if !path.is_file() {
        return Err(format!("找不到 HoYo 資料庫：{}", path.display()));
    }
    let copy = ReadOnlyCopy::new(path).map_err(|e| format!("複製 HoYo 資料庫失敗：{e}"))?;
    let c = copy.open()?;
    let mut st = c
        .prepare("SELECT business, CAST(uid AS TEXT), id, CAST(gacha_type AS TEXT), CAST(gacha_id AS TEXT), rank_type, count, time, lang, name, item_type, item_id FROM HG_GACHA_RECORDS ORDER BY business, uid, id")
        .map_err(|e| format!("讀取 HoYo 資料庫失敗（不是 HoYo.Gacha 資料庫？）：{e}"))?;
    let mut rows = st.query([]).map_err(|e| format!("讀取 HoYo 資料庫失敗：{e}"))?;
    let mut out = vec![];
    let mut skipped = BTreeMap::new();
    while let Some(r) = rows.next().map_err(|e| format!("讀取 HoYo 資料列失敗：{e}"))? {
        let get_s = |i: usize| -> Result<String, String> { r.get::<_, Option<String>>(i).map(|v| v.unwrap_or_default()).map_err(|e| format!("讀取 HoYo 資料列失敗：{e}")) };
        let biz: i64 = r.get(0).map_err(|e| format!("讀取 HoYo 資料列失敗：{e}"))?;
        let (uid, id, gt, gid) = (get_s(1)?, get_s(2)?, get_s(3)?, get_s(4)?);
        let rank: i64 = r.get(5).map_err(|e| format!("讀取 HoYo 資料列失敗：{e}"))?;
        let cnt: i64 = r.get(6).map_err(|e| format!("讀取 HoYo 資料列失敗：{e}"))?;
        let (tm, lang, name, itype, iid) = (get_s(7)?, get_s(8)?, get_s(9)?, get_s(10)?, get_s(11)?);
        let Some(game) = hoyo_business(biz) else {
            *skipped.entry(format!("business:{biz}")).or_default() += 1;
            continue;
        };
        let mut ms = 0;
        if !tm.trim().is_empty() {
            ms = DateTime::parse_from_rfc3339(&tm).map_err(|_| format!("HoYo 資料庫紀錄 {id} 的 time 格式錯誤：{tm}，未寫入任何資料"))?.timestamp_millis();
        }
        let raw = serde_json::json!({"business": biz, "uid": uid, "id": id, "gacha_type": gt, "gacha_id": gid, "rank_type": rank, "count": cnt, "time": tm, "lang": lang, "name": name, "item_type": itype, "item_id": iid});
        out.push(genshin_fix(ImportRow { game: game.into(), uid: uid.trim().into(), native_type: gt, pool_id: gid, record_id: id, item_id: iid, name, item_type: itype, lang, time_raw: tm, time_ms: ms, rank: rank as i32, count: cnt as i32, raw: raw.to_string() }));
    }
    Ok((out, skipped))
}

pub fn import_hoyo(store: &Store, path: &Path) -> Result<ImportResult, String> {
    let (rows, skipped) = read_hoyo(path)?;
    let mut res = ImportResult { skipped, ..Default::default() };
    store.import_rows(&rows, "hoyo-db", &mut res).map_err(|e| format!("寫入失敗，未寫入任何資料：{e}"))?;
    Ok(res)
}

/// 異環：NTE_Gacha_Exporter（Anong0u0，MIT）的公開 JSON（info.schema = nte-gacha-export，2.0–2.2）。
/// 檔案裡沒有遊戲 UID，全部放進同一個「異環（匯入）」帳號；卡池分類照該工具的 pool_id 規則。
/// 時間是工具輸出的本機時間（沒有時區），照這台電腦的時區解讀。
pub const NTE_UID: &str = "nte-import";

pub fn nte_pool_kind(pool_id: &str) -> Option<&'static str> {
    match pool_id {
        "CardPool_Character" => Some("monopoly_limited"),
        "CardPool_NewRole" => Some("monopoly_standard"),
        p if p.starts_with("ForkLottery_") => Some("fork_lottery"),
        _ => None,
    }
}

pub fn parse_nte(data: &[u8]) -> Result<Vec<ImportRow>, String> {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let f: Value = serde_json::from_slice(data).map_err(|e| format!("異環匯出檔格式錯誤：{e}"))?;
    if f["info"]["schema"].as_str() != Some("nte-gacha-export") {
        return Err("這不是 NTE Gacha Exporter 的匯出檔（info.schema 不是 nte-gacha-export）".into());
    }
    let ver = f["info"]["schema_version"].as_str().unwrap_or("");
    if !matches!(ver, "2.0" | "2.1" | "2.2") {
        return Err(format!("不支援的匯出檔版本：{ver}（只接受 2.0–2.2）"));
    }
    let lang = f["info"]["locale"].as_str().unwrap_or("").to_string();
    let list = f["nte"]["list"].as_array().ok_or("異環匯出檔缺少 nte.list")?;
    let mut out = vec![];
    for (i, it) in list.iter().enumerate() {
        let i = i + 1;
        let g = |k: &str| flex(&it[k]).map_err(|_| format!("第 {i} 筆的 {k} 格式錯誤"));
        let (rid, pool_id) = (g("record_id")?, g("pool_id")?);
        if rid.is_empty() || pool_id.is_empty() {
            return Err(format!("第 {i} 筆缺少 record_id 或 pool_id"));
        }
        let kind = nte_pool_kind(&pool_id).ok_or_else(|| format!("第 {i} 筆的卡池 {pool_id} 不認得"))?;
        let rank: i32 = match g("rarity")?.as_str() {
            "" => 0,
            r => r.parse().map_err(|_| format!("第 {i} 筆的 rarity 不是整數"))?,
        };
        let cs = g("count")?;
        let count: i32 = if cs.is_empty() { 1 } else { cs.parse().map_err(|_| format!("第 {i} 筆的 count 不是整數"))? };
        let t = g("time")?;
        let mut ms = 0;
        if !t.is_empty() {
            let nd = NaiveDateTime::parse_from_str(&t, "%Y-%m-%d %H:%M:%S").map_err(|_| format!("第 {i} 筆的 time 格式錯誤：{t}"))?;
            ms = nd.and_local_timezone(chrono::Local).earliest().map(|d| d.timestamp_millis()).unwrap_or(0);
        }
        let pool = { let b = g("lottery_id")?; if b.is_empty() { pool_id.clone() } else { b } };
        out.push(ImportRow { game: GAME_NTE.into(), uid: NTE_UID.into(), native_type: kind.into(), pool_id: pool, record_id: rid, item_id: g("item_id")?, name: g("item_name")?, item_type: g("record_type")?, lang: lang.clone(), time_raw: t, time_ms: ms, rank, count, raw: it.to_string() });
    }
    if out.is_empty() {
        return Err("匯出檔裡沒有紀錄".into());
    }
    Ok(out)
}

pub fn import_nte(store: &Store, path: &Path) -> Result<ImportResult, String> {
    let data = std::fs::read(path).map_err(|_| "找不到或無法讀取匯出檔".to_string())?;
    if data.len() > 256 << 20 {
        return Err("匯出檔過大".into());
    }
    let rows = parse_nte(&data)?;
    let mut res = ImportResult::default();
    store.import_rows(&rows, "nte-export", &mut res).map_err(|e| format!("寫入失敗，未寫入任何資料：{e}"))?;
    Ok(res)
}

/// 藍色星原：AP-Url（33kurumi/AP-Url，MIT）的帳號檔 records.json（schema = lsxy-gacha-ocr），
/// 或它的「JSON 新增導入」格式（data/templates/json-import-example.json）。只照公開格式寫讀取器，沒有用它的程式碼。
///
/// - AP-Url 以 OCR 讀遊戲畫面，時間只到分鐘、沒有唯一 ID。編號用「卡池內同一分鐘的第幾抽」：
///   `YYYYMMDDHHMM-NN`，NN 依抽卡先後（有 draw_index 用它，沒有就照檔案順序）。
/// - 待確認的列（星級沒有證據、五星判定衝突、沒有時間或不認得的卡池）不寫入，只計入略過並說明原因；
///   它們仍佔住同一分鐘裡的位置，之後在 AP-Url 核對好重新匯入時，編號不會錯開。
/// - 名稱待確認（suspect）的列照樣寫入：位置與星級可信，只是名稱可能是錯字。
/// - 時間照 AP-Url 的寫法視為 UTC+8。
pub const PROMILIA_UID: &str = "promilia-import";

#[derive(Debug, Default, PartialEq)]
pub struct ApUrlParsed {
    pub rows: Vec<ImportRow>,
    /// 原因 → 筆數
    pub pending: BTreeMap<String, i64>,
    /// 名稱待確認但已寫入的筆數
    pub suspect: i64,
}

fn apurl_pool(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "弦定观测" | "弦定觀測" | "limited" => Some("limited"),
        "羁点观测" | "羈點觀測" | "bond" => Some("bond"),
        "角色常驻" | "角色常駐" | "standard" => Some("standard"),
        "灵子常驻" | "靈子常駐" | "spirit" => Some("spirit"),
        "新手观测" | "新手觀測" | "beginner" => Some("beginner"),
        _ => None,
    }
}

fn apurl_stars(v: &Value) -> Option<i32> {
    let t = match v {
        Value::Number(n) => n.as_i64()?.to_string(),
        Value::String(s) => s.trim().to_uppercase(),
        _ => return None,
    };
    let n = match t.as_str() {
        "SSR" => 5,
        "SR" => 4,
        "R" => 3,
        _ if !t.is_empty() && t.chars().all(|c| c == '★' || c == '⭐') => t.chars().count() as i32,
        _ => t.trim_end_matches(['星', '★']).trim().parse().ok()?,
    };
    (3..=5).contains(&n).then_some(n)
}

/// 「2026-11-28 02:48」（可帶秒）→ (分鐘鍵 202611280248, 毫秒，UTC+8)。
fn apurl_time(raw: &str) -> Option<(String, i64)> {
    let t = raw.trim().replace('/', "-");
    let nd = NaiveDateTime::parse_from_str(&t, "%Y-%m-%d %H:%M").or_else(|_| NaiveDateTime::parse_from_str(&t, "%Y-%m-%d %H:%M:%S")).ok()?;
    let tz = FixedOffset::east_opt(8 * 3600)?;
    let ms = nd.and_local_timezone(tz).single()?.timestamp_millis();
    Some((nd.format("%Y%m%d%H%M").to_string(), ms))
}

pub fn parse_apurl(data: &[u8]) -> Result<ApUrlParsed, String> {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let f: Value = serde_json::from_slice(data).map_err(|e| format!("AP-Url 檔案格式錯誤：{e}"))?;
    let (list, uid) = match &f {
        Value::Array(a) => (a.clone(), String::new()),
        Value::Object(_) => {
            if let Some(sc) = f["schema"].as_str() {
                if sc != "lsxy-gacha-ocr" {
                    return Err(format!("這不是 AP-Url 的紀錄檔（schema 是 {sc}）"));
                }
            }
            let list = f["records"].as_array().ok_or("找不到 records 紀錄陣列；請選 AP-Url 帳號資料夾裡的 records.json，或它的 JSON 匯入格式")?;
            (list.clone(), flex(&f["uid"]).unwrap_or_default())
        }
        _ => return Err("檔案最外層應該是物件或陣列".into()),
    };
    if !uid.is_empty() && !(uid.len() <= 32 && uid.chars().all(|c| c.is_ascii_digit())) {
        return Err("檔案裡的 UID 不是 1～32 位數字".into());
    }
    let uid = if uid.is_empty() { PROMILIA_UID.to_string() } else { uid };
    if list.len() > 200_000 {
        return Err("紀錄超過 200000 筆，請分開匯入".into());
    }
    struct Slot {
        pool: &'static str,
        minute: String,
        ms: i64,
        order: (i64, usize),
        row: Option<ImportRow>,
    }
    let mut out = ApUrlParsed::default();
    let mut pend = |why: &str| *out.pending.entry(why.to_string()).or_default() += 1;
    let mut slots: Vec<Slot> = vec![];
    let mut seen_suspect = 0;
    for (i, it) in list.iter().enumerate() {
        if !it.is_object() {
            pend("不是紀錄物件");
            continue;
        }
        let row_uid = flex(&it["uid"]).unwrap_or_default();
        if !row_uid.is_empty() && row_uid != uid && uid != PROMILIA_UID {
            return Err(format!("第 {} 筆的 UID 與檔案不同，請分帳號匯入", i + 1));
        }
        let cat = flex(&it["pool_category"]).unwrap_or_default();
        let Some(pool) = apurl_pool(&cat) else {
            pend("卡池分類不認得");
            continue;
        };
        let Some((minute, ms)) = apurl_time(&flex(&it["time"]).unwrap_or_default()) else {
            pend("沒有可用的時間");
            continue;
        };
        let count = match flex(&it["count"]).unwrap_or_default().as_str() {
            "" => 1,
            c => c.parse::<usize>().ok().filter(|n| (1..=1000).contains(n)).ok_or_else(|| format!("第 {} 筆的 count 不是 1～1000", i + 1))?,
        };
        let draw = it["draw_index"].as_i64().unwrap_or(0);
        let stars = apurl_stars(&it["stars"]);
        let flag = |k: &str| it[k].as_bool().unwrap_or(false);
        let name = flex(&it["name"]).unwrap_or_default();
        let ok = stars.is_some() && !flag("rarity_unverified") && !flag("gold_conflict") && !name.is_empty();
        if !ok {
            pend(if name.is_empty() { "沒有名稱" } else { "星級待確認" });
        } else if flag("suspect") {
            seen_suspect += count as i64;
        }
        for _ in 0..count {
            let row = ok.then(|| {
                let raw = serde_json::json!({
                    "pool_category": it["pool_category"], "pool_name": it["pool_name"], "time": it["time"], "name": it["name"],
                    "type": it["type"], "stars": it["stars"], "draw_index": it["draw_index"], "suspect": it["suspect"], "source": it["source"],
                });
                ImportRow {
                    game: GAME_PROMILIA.into(),
                    uid: uid.clone(),
                    native_type: pool.into(),
                    pool_id: flex(&it["pool_name"]).unwrap_or_default(),
                    record_id: String::new(),
                    item_id: String::new(),
                    name: name.clone(),
                    item_type: flex(&it["type"]).unwrap_or_default(),
                    lang: "zh-cn".into(),
                    time_raw: flex(&it["time"]).unwrap_or_default(),
                    time_ms: ms,
                    rank: stars.unwrap_or(0),
                    count: 1,
                    raw: raw.to_string(),
                }
            });
            slots.push(Slot { pool, minute: minute.clone(), ms, order: (draw, i), row });
        }
    }
    out.suspect = seen_suspect;
    // 每個卡池判斷檔案順序是新到舊還是舊到新（AP-Url 與它的範例都是新的在前）。
    let mut newest_first: BTreeMap<&str, bool> = BTreeMap::new();
    for pool in ["limited", "bond", "standard", "spirit", "beginner"] {
        let ts: Vec<i64> = slots.iter().filter(|s| s.pool == pool).map(|s| s.ms).collect();
        newest_first.insert(pool, !matches!((ts.first(), ts.last()), (Some(a), Some(b)) if a < b));
    }
    let mut groups: BTreeMap<(&str, String), Vec<usize>> = BTreeMap::new();
    for (k, s) in slots.iter().enumerate() {
        groups.entry((s.pool, s.minute.clone())).or_default().push(k);
    }
    for ((pool, minute), mut idx) in groups {
        let all_drawn = idx.iter().all(|&k| slots[k].order.0 > 0);
        if all_drawn {
            idx.sort_by_key(|&k| slots[k].order);
        } else if newest_first[pool] {
            idx.reverse();
        }
        for (n, k) in idx.into_iter().enumerate() {
            if let Some(mut r) = slots[k].row.take() {
                r.record_id = format!("{minute}-{:02}", n + 1);
                out.rows.push(r);
            }
        }
    }
    if out.rows.is_empty() && out.pending.is_empty() {
        return Err("檔案裡沒有紀錄".into());
    }
    Ok(out)
}

/// 匯入 AP-Url 檔案；回傳結果與要提醒使用者的事項。
pub fn import_apurl(store: &Store, path: &Path) -> Result<(ImportResult, Vec<String>), String> {
    let data = std::fs::read(path).map_err(|_| "找不到或無法讀取檔案".to_string())?;
    if data.len() > 128 << 20 {
        return Err("檔案過大".into());
    }
    let p = parse_apurl(&data)?;
    let mut res = ImportResult::default();
    let mut notes = vec![];
    let pending: i64 = p.pending.values().sum();
    if pending > 0 {
        res.skipped.insert(GAME_PROMILIA.into(), pending);
        let why: Vec<String> = p.pending.iter().map(|(k, v)| format!("{k} {v} 筆")).collect();
        notes.push(format!("有 {pending} 筆待確認，沒有匯入（{}）。請先在 AP-Url 核對後再匯入一次，已匯入的不會重複。", why.join("、")));
    }
    if p.suspect > 0 {
        notes.push(format!("有 {} 筆名稱在 AP-Url 標示待確認，已照原樣匯入，名稱可能有錯字。", p.suspect));
    }
    if !p.rows.is_empty() {
        store.import_rows(&p.rows, "apurl", &mut res).map_err(|e| format!("寫入失敗，未寫入任何資料：{e}"))?;
    }
    Ok((res, notes))
}

/// 試算表公式注入防護：開頭為 = + - @ 的欄位前加單引號。
fn cell(s: &str) -> String {
    if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    }
}

/// CSV 後面附加的欄位（0.3.0 起）：本程式可以把自己匯出的 CSV 匯回去（備份還原、換電腦）。
const CSV_EXTRA: [&str; 6] = ["卡池代號", "卡池ID", "物品ID", "原名", "物品類型", "時間(ms)"];

/// 匯出 CSV（含 BOM，Excel 可直接開啟中文）；前 10 欄與 Go 版相同，後面附加還原用的欄位。
pub fn export_csv(store: &Store, acc: i64, path: &Path) -> Result<usize, String> {
    let recs = store.pulls(acc, "")?;
    let mut w = csv::Writer::from_writer(Vec::from(&b"\xEF\xBB\xBF"[..]));
    let e = |e: csv::Error| format!("寫入 CSV 失敗：{e}");
    let mut head = vec!["類型", "卡池類型", "卡池", "名稱", "星級", "免費", "新獲得", "贈禮", "時間戳(ms)", "seqId"];
    head.extend(CSV_EXTRA);
    w.write_record(head).map_err(e)?;
    for x in &recs {
        let pt = pool_type_name(&x.game, &x.pool_type);
        let rank = if x.game == GAME_SILVER && x.rarity == 0 { game_of(GAME_SILVER).map(|g| g.tiers[0].label.to_string()).unwrap_or_default() } else { x.rarity.to_string() };
        w.write_record([
            cell(&x.kind), cell(&pt), cell(&x.pool_name), cell(&x.item_name), rank, x.is_free.to_string(), x.is_new.to_string(), x.gift.to_string(), cell(&x.gacha_ts), cell(&x.seq_id),
            cell(&x.pool_type), cell(&x.pool_id), cell(&x.item_id), cell(&x.orig_name), cell(&x.item_type), x.time_ms.to_string(),
        ])
        .map_err(e)?;
    }
    let buf = w.into_inner().map_err(|e| format!("寫入 CSV 失敗：{e}"))?;
    let tmp = path.with_extension("csv.tmp");
    std::fs::write(&tmp, buf).map_err(|e| format!("寫入檔案失敗：{e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("寫入檔案失敗：{e}"))?;
    Ok(recs.len())
}

/// 還原 cell() 加的單引號。
fn uncell(s: &str) -> String {
    match s.strip_prefix('\'') {
        Some(rest) if rest.starts_with(['=', '+', '-', '@', '\t', '\r']) => rest.to_string(),
        _ => s.to_string(),
    }
}

/// 匯回本程式匯出的 CSV 到指定帳號（重複的自動略過）。終末地與白銀之城的紀錄有 CSV 存不下的欄位，不支援。
pub fn import_backup_csv(store: &Store, acc: i64, path: &Path) -> Result<ImportResult, String> {
    let a = store.account(acc)?;
    if a.game == GAME_ENDFIELD || a.game == GAME_SILVER || a.game.is_empty() {
        return Err("終末地與白銀之城的紀錄不能從 CSV 還原，請改用原本的更新或匯入方式".into());
    }
    let g = game_of(&a.game).ok_or("未知的遊戲")?;
    let data = std::fs::read(path).map_err(|e| format!("讀取檔案失敗：{e}"))?;
    let data = data.strip_prefix(b"\xEF\xBB\xBF".as_slice()).unwrap_or(&data);
    let mut rd = csv::ReaderBuilder::new().flexible(true).from_reader(data);
    let head: Vec<String> = rd.headers().map_err(|e| format!("CSV 格式不符：{e}"))?.iter().map(str::to_string).collect();
    let col = |n: &str| head.iter().position(|h| h == n);
    let need = ["名稱", "星級", "時間戳(ms)", "seqId", "卡池代號", "卡池ID", "物品ID", "原名", "物品類型", "時間(ms)"];
    let idx: Vec<usize> = need.iter().map(|n| col(n).ok_or(format!("不是本程式 0.3.0 以後匯出的 CSV（缺少「{n}」欄）"))).collect::<Result<_, _>>()?;
    let mut rows = vec![];
    let mut res = ImportResult::default();
    for (i, rec) in rd.records().enumerate() {
        let rec = rec.map_err(|e| format!("第 {} 行讀不了：{e}", i + 2))?;
        let f = |k: usize| uncell(rec.get(idx[k]).unwrap_or("").trim());
        let native = f(4);
        if g.category(&native).is_none() {
            *res.skipped.entry(format!("不認得的卡池 {native}")).or_default() += 1;
            continue;
        }
        let rank: i32 = f(1).parse().map_err(|_| format!("第 {} 行的星級不是數字", i + 2))?;
        let record_id = f(3);
        if record_id.is_empty() {
            return Err(format!("第 {} 行缺少 seqId", i + 2));
        }
        let orig = f(7);
        rows.push(ImportRow {
            game: a.game.clone(),
            uid: a.uid.clone(),
            native_type: native,
            pool_id: f(5),
            record_id,
            item_id: f(6),
            name: if orig.is_empty() { f(0) } else { orig },
            item_type: f(8),
            lang: String::new(),
            time_raw: f(2),
            time_ms: f(9).parse().unwrap_or(0),
            rank,
            count: 1,
            raw: String::new(),
        });
    }
    let n = store.insert_sync_rows(acc, &a.game, &rows, "csv")?;
    if n > 0 {
        res.added.insert(a.game.clone(), n);
    }
    let dup = rows.len() as i64 - n;
    if dup > 0 {
        res.skipped.insert("重複".into(), dup);
    }
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::temp_store;

    const UIGF: &str = r#"{"info":{"version":"v4.0"},"hkrpg":[{"uid":"800","timezone":8,"lang":"zh-tw","list":[
        {"id":"1","gacha_type":"11","gacha_id":"2001","item_id":"1102","count":"1","time":"2023-04-27 10:00:00","name":"希兒","item_type":"角色","rank_type":"5"},
        {"id":"2","gacha_type":"1","item_id":20000,"time":"2023-04-27 10:00:01","name":"武器","item_type":"光錐","rank_type":3}]}],
        "hk4e":[{"uid":"1","timezone":8,"list":[{"id":"9","gacha_type":"400","uigf_gacha_type":"301","rank_type":"5","time":"2024-07-04 10:00:00","name":"神里綾華","item_id":""}]}],
        "hk4e_ugc":[{"uid":"1","list":[{"id":"8"}]}]}"#;

    #[test]
    fn uigf_parse_and_import() {
        let (rows, skipped) = parse_uigf(UIGF.as_bytes()).unwrap();
        assert_eq!(rows.len(), 3);
        let hsr: Vec<_> = rows.iter().filter(|r| r.game == GAME_HSR).collect();
        assert_eq!(hsr[0].time_ms, 1682560800000);
        assert_eq!(hsr[1].item_id, "20000");
        assert_eq!(skipped.get("hk4e_ugc"), Some(&1));
        let gi = rows.iter().find(|r| r.game == GAME_GENSHIN).unwrap();
        assert_eq!((gi.native_type.as_str(), gi.pool_id.as_str(), gi.item_id.as_str()), ("301", "400", "10000002"), "400 併進 301、用名稱補物品 ID");
        assert!(parse_uigf(br#"{"info":{"version":"v3.0"}}"#).unwrap_err().contains("v4"));
        assert!(parse_uigf(br#"{"info":{"version":"v4.0"},"nap":[{"uid":"1","list":[{"id":"1"}]}]}"#).is_err());
        let (_d, s) = temp_store();
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("u.json");
        std::fs::write(&p, UIGF).unwrap();
        assert_eq!(import_uigf(&s, &p).unwrap().added.get(GAME_HSR), Some(&2));
        assert_eq!(import_uigf(&s, &p).unwrap().added.get(GAME_HSR), None);
    }

    #[test]
    fn hoyo_db_copy_is_readonly() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("HoYo.Gacha.v1.db");
        {
            let c = rusqlite::Connection::open(&p).unwrap();
            c.execute_batch(
                "CREATE TABLE HG_GACHA_RECORDS(business INTEGER, uid INTEGER, id TEXT, gacha_type INTEGER, gacha_id INTEGER, rank_type INTEGER, count INTEGER, time TEXT, lang TEXT, name TEXT, item_type TEXT, item_id TEXT);
                 INSERT INTO HG_GACHA_RECORDS VALUES(1, 800, '1', 11, NULL, 5, 1, '2023-04-27T10:00:00+08:00', 'zh-tw', '希兒', '角色', '1102');
                 INSERT INTO HG_GACHA_RECORDS VALUES(2, 900, '5', 2, 1001, 4, 1, '2024-07-04T10:00:00+08:00', 'zh-tw', '比利', '代理人', '1081');
                 INSERT INTO HG_GACHA_RECORDS VALUES(0, 100, '7', 301, 1, 5, 1, '2024-07-04T10:00:00+08:00', 'zh-tw', 'x', 'y', '1');",
            )
            .unwrap();
        }
        let before = std::fs::read(&p).unwrap();
        let (_d, s) = temp_store();
        let r = import_hoyo(&s, &p).unwrap();
        assert_eq!(r.added.get(GAME_HSR), Some(&1));
        assert_eq!(r.added.get(GAME_ZZZ), Some(&1));
        assert_eq!(r.added.get(GAME_GENSHIN), Some(&1));
        assert_eq!(std::fs::read(&p).unwrap(), before);
    }

    #[test]
    fn nte_export_import() {
        let doc = r#"{"info":{"schema":"nte-gacha-export","schema_version":"2.2","locale":"zh-Hant"},"nte":{"list":[
          {"record_id":"a1","source_order":0,"record_type":"monopoly","time":"2026-04-30 17:02:15","pool_id":"CardPool_Character","lottery_id":"Lottery_Nanali","pool_name":"王牌一代目","item_id":"1004","item_name":"娜娜莉","rarity":5,"count":1},
          {"record_id":"a2","source_order":1,"record_type":"fork","time":"2026-05-01 10:00:00","pool_id":"ForkLottery_A","item_id":"x","item_name":"弧盤","rarity":4,"count":1}],"user":{}}}"#.as_bytes();
        let rows = parse_nte(doc).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].native_type.as_str(), rows[0].pool_id.as_str(), rows[0].rank), ("monopoly_limited", "Lottery_Nanali", 5));
        assert_eq!(rows[1].native_type, "fork_lottery");
        assert!(parse_nte(br#"{"info":{"schema":"other"}}"#).is_err());
        assert!(parse_nte(br#"{"info":{"schema":"nte-gacha-export","schema_version":"9.9"},"nte":{"list":[]}}"#).is_err());
        let bad = String::from_utf8_lossy(doc).replace("CardPool_Character", "CardPool_Unknown");
        assert!(parse_nte(bad.as_bytes()).is_err(), "不認得的卡池整份不匯入");
        let (_d, s) = temp_store();
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("nte.json");
        std::fs::write(&p, doc).unwrap();
        assert_eq!(import_nte(&s, &p).unwrap().added.get(GAME_NTE), Some(&2));
        assert_eq!(import_nte(&s, &p).unwrap().added.get(GAME_NTE), None, "重複匯入不會多");
    }

    #[test]
    fn export_has_bom_and_guards_formulas() {
        let (_d, s) = temp_store();
        let mut res = ImportResult::default();
        s.import_rows(&[ImportRow { game: GAME_SILVER.into(), uid: "u".into(), native_type: "limited".into(), record_id: "1".into(), name: "=cmd".into(), rank: 0, count: 1, ..Default::default() }], "t", &mut res).unwrap();
        let acc = s.accounts().unwrap().remove(0);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("o.csv");
        assert_eq!(export_csv(&s, acc.id, &p).unwrap(), 1);
        let b = std::fs::read(&p).unwrap();
        assert!(b.starts_with(b"\xEF\xBB\xBF"));
        let t = String::from_utf8(b).unwrap();
        assert!(t.contains("'=cmd"), "{t}");
        assert!(import_backup_csv(&s, acc.id, &p).unwrap_err().contains("白銀之城"));
    }

    #[test]
    fn apurl_records_and_example() {
        // AP-Url 帳號檔：新的在前；同一分鐘兩抽用 draw_index 排先後；待確認的列略過但佔位置
        let doc = r#"{"schema":"lsxy-gacha-ocr","schema_version":1,"uid":"123456789","records":[
          {"pool_category":"弦定观测","time":"2026-11-28 02:48","name":"涂山小玉","type":"角色","stars":5,"pool_name":"桃笺为契","draw_index":12,"source":"ocr"},
          {"pool_category":"弦定观测","time":"2026-11-28 02:48","name":"枫糖","type":"角色","stars":4,"draw_index":11,"suspect":true},
          {"pool_category":"弦定观测","time":"2026-11-28 02:48","name":"某灵子","type":"灵子","stars":0,"draw_index":10,"rarity_unverified":true},
          {"pool_category":"灵子常驻","time":"2026-11-27 10:00","name":"魂引","type":"灵子","stars":"3星"},
          {"pool_category":"未知分类","time":"2026-11-27 10:00","name":"x","stars":3}
        ]}"#;
        let p = parse_apurl(doc.as_bytes()).unwrap();
        assert_eq!(p.rows.len(), 3);
        let id = |n: &str| p.rows.iter().find(|r| r.name == n).unwrap().record_id.clone();
        assert_eq!(id("枫糖"), "202611280248-02", "待確認的第 10 抽佔第 1 個位置");
        assert_eq!(id("涂山小玉"), "202611280248-03");
        assert_eq!(id("魂引"), "202611271000-01");
        assert_eq!(p.rows.iter().find(|r| r.name == "涂山小玉").unwrap().rank, 5);
        assert_eq!(p.pending.get("星級待確認"), Some(&1));
        assert_eq!(p.pending.get("卡池分類不認得"), Some(&1));
        assert_eq!(p.suspect, 1);
        // UTC+8：2026-11-28 02:48 = 2026-11-27T18:48Z
        assert_eq!(p.rows.iter().find(|r| r.name == "涂山小玉").unwrap().time_ms, 1_795_805_280_000);

        // 匯入範例格式（沒有 draw_index，新的在前）＋ count
        let ex = r#"{"uid":"123456789","records":[
          {"pool_category":"羁点观测","time":"2026-11-28 02:47","name":"魂引","type":"灵子","stars":3,"count":2},
          {"pool_category":"羁点观测","time":"2026-11-28 02:47","name":"星砂","type":"灵子","stars":"SR"}
        ]}"#;
        let q = parse_apurl(ex.as_bytes()).unwrap();
        let ids: Vec<(String, String)> = q.rows.iter().map(|r| (r.record_id.clone(), r.name.clone())).collect();
        assert_eq!(ids, vec![("202611280247-01".into(), "星砂".into()), ("202611280247-02".into(), "魂引".into()), ("202611280247-03".into(), "魂引".into())]);
        assert!(parse_apurl(br#"{"schema":"other","records":[]}"#).is_err());
        assert!(parse_apurl(br#"{"uid":"abc","records":[]}"#).is_err(), "UID 只能是數字");

        // 寫入：重複匯入不會多；之後核對好的那一抽補進原位
        let (_d, s) = crate::db::tests::temp_store();
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("records.json");
        std::fs::write(&f, doc).unwrap();
        let (r, notes) = import_apurl(&s, &f).unwrap();
        assert_eq!(r.added.get(GAME_PROMILIA), Some(&3));
        assert_eq!(r.skipped.get(GAME_PROMILIA), Some(&2));
        assert!(notes.iter().any(|n| n.contains("待確認")));
        assert_eq!(import_apurl(&s, &f).unwrap().0.added.get(GAME_PROMILIA), None);
        std::fs::write(&f, doc.replace(r#""stars":0,"draw_index":10,"rarity_unverified":true"#, r#""stars":3,"draw_index":10"#)).unwrap();
        assert_eq!(import_apurl(&s, &f).unwrap().0.added.get(GAME_PROMILIA), Some(&1));
        let acc = s.accounts().unwrap().into_iter().find(|a| a.game == GAME_PROMILIA).unwrap();
        assert_eq!((acc.uid.as_str(), acc.pull_count), ("123456789", 4));
    }

    #[test]
    fn backup_csv_round_trip() {
        let (_d, s) = temp_store();
        let a = s.ensure_account(crate::games::GAME_WUWA, "100001").unwrap();
        let row = |id: &str, name: &str, rank: i32| ImportRow {
            game: crate::games::GAME_WUWA.into(), uid: "100001".into(), native_type: "1".into(), pool_id: "1".into(), record_id: id.into(), item_id: "1402".into(),
            name: name.into(), item_type: "角色".into(), time_raw: "2026-05-01 10:00:00".into(), time_ms: 1_777_600_800_000, rank, count: 1, ..Default::default()
        };
        assert_eq!(s.insert_sync_rows(a, crate::games::GAME_WUWA, &[row("20260501100000-00", "-秧秧", 4), row("20260501100000-01", "今汐", 5)], "t").unwrap(), 2);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("w.csv");
        export_csv(&s, a, &p).unwrap();
        // 換一台電腦：新帳號匯回
        let b = s.ensure_account(crate::games::GAME_WUWA, "100002").unwrap();
        let r = import_backup_csv(&s, b, &p).unwrap();
        assert_eq!(r.added.get(crate::games::GAME_WUWA), Some(&2));
        let back = s.pulls(b, "").unwrap();
        let orig = s.pulls(a, "").unwrap();
        let key = |x: &crate::record::Record| (x.pool_type.clone(), x.pool_id.clone(), x.seq_id.clone(), x.item_id.clone(), x.item_name.clone(), x.rarity, x.time_ms, x.gacha_ts.clone(), x.item_type.clone());
        assert_eq!(back.iter().map(key).collect::<Vec<_>>(), orig.iter().map(key).collect::<Vec<_>>());
        assert_eq!(back[0].item_name, "-秧秧", "公式防護的單引號要拿掉");
        let r = import_backup_csv(&s, b, &p).unwrap();
        assert_eq!(r.skipped.get("重複"), Some(&2));
        std::fs::write(&p, "類型,名稱\n角色,x\n").unwrap();
        assert!(import_backup_csv(&s, b, &p).unwrap_err().contains("0.3.0"));
    }
}
