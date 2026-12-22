//! UIGF v4 與 HoYo.Gacha 資料庫匯入、CSV 匯出（行為對齊 Go 版 import_uigf.go / import_hoyo.go / exportCSV）。
//! 匯入一律先完整解析驗證，通過後才在單一交易內寫入；HoYo 資料庫只讀複本，原檔不會被開啟。

use crate::db::{ImportResult, Store};
use crate::games::{game_of, pool_type_name, GAME_HSR, GAME_SILVER, GAME_ZZZ};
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
    for name in ["hk4e", "hk4e_ugc"] {
        if let Some(bs) = f[name].as_array() {
            let n: i64 = bs.iter().map(|b| b["list"].as_array().map(|l| l.len() as i64).unwrap_or(0)).sum();
            if n > 0 || !bs.is_empty() {
                *skipped.entry(name.to_string()).or_default() += n;
            }
        }
    }
    let mut out = vec![];
    for (sec, game) in [("nap", GAME_ZZZ), ("hkrpg", GAME_HSR)] {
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
                out.push(ImportRow { game: game.into(), uid: uid.clone(), native_type: gt, pool_id: g("gacha_id")?, record_id: id, item_id: g("item_id")?, name: g("name")?, item_type: g("item_type")?, lang: lang.clone(), time_raw: t, time_ms: ms, rank, count, raw: it.to_string() });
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
        out.push(ImportRow { game: game.into(), uid: uid.trim().into(), native_type: gt, pool_id: gid, record_id: id, item_id: iid, name, item_type: itype, lang, time_raw: tm, time_ms: ms, rank: rank as i32, count: cnt as i32, raw: raw.to_string() });
    }
    Ok((out, skipped))
}

pub fn import_hoyo(store: &Store, path: &Path) -> Result<ImportResult, String> {
    let (rows, skipped) = read_hoyo(path)?;
    let mut res = ImportResult { skipped, ..Default::default() };
    store.import_rows(&rows, "hoyo-db", &mut res).map_err(|e| format!("寫入失敗，未寫入任何資料：{e}"))?;
    Ok(res)
}

/// 試算表公式注入防護：開頭為 = + - @ 的欄位前加單引號。
fn cell(s: &str) -> String {
    if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    }
}

/// 匯出 CSV（含 BOM，Excel 可直接開啟中文）；欄位與 Go 版相同。
pub fn export_csv(store: &Store, acc: i64, path: &Path) -> Result<usize, String> {
    let recs = store.pulls(acc, "")?;
    let mut w = csv::Writer::from_writer(Vec::from(&b"\xEF\xBB\xBF"[..]));
    let e = |e: csv::Error| format!("寫入 CSV 失敗：{e}");
    w.write_record(["類型", "卡池類型", "卡池", "名稱", "星級", "免費", "新獲得", "贈禮", "時間戳(ms)", "seqId"]).map_err(e)?;
    for x in &recs {
        let pt = pool_type_name(&x.game, &x.pool_type);
        let rank = if x.game == GAME_SILVER && x.rarity == 0 { game_of(GAME_SILVER).map(|g| g.tiers[0].label.to_string()).unwrap_or_default() } else { x.rarity.to_string() };
        w.write_record([cell(&x.kind), cell(&pt), cell(&x.pool_name), cell(&x.item_name), rank, x.is_free.to_string(), x.is_new.to_string(), x.gift.to_string(), cell(&x.gacha_ts), cell(&x.seq_id)]).map_err(e)?;
    }
    let buf = w.into_inner().map_err(|e| format!("寫入 CSV 失敗：{e}"))?;
    let tmp = path.with_extension("csv.tmp");
    std::fs::write(&tmp, buf).map_err(|e| format!("寫入檔案失敗：{e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("寫入檔案失敗：{e}"))?;
    Ok(recs.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::temp_store;

    const UIGF: &str = r#"{"info":{"version":"v4.0"},"hkrpg":[{"uid":"800","timezone":8,"lang":"zh-tw","list":[
        {"id":"1","gacha_type":"11","gacha_id":"2001","item_id":"1102","count":"1","time":"2023-04-27 10:00:00","name":"希兒","item_type":"角色","rank_type":"5"},
        {"id":"2","gacha_type":"1","item_id":20000,"time":"2023-04-27 10:00:01","name":"武器","item_type":"光錐","rank_type":3}]}],
        "hk4e":[{"uid":"1","list":[{"id":"9"}]}]}"#;

    #[test]
    fn uigf_parse_and_import() {
        let (rows, skipped) = parse_uigf(UIGF.as_bytes()).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].time_ms, 1682560800000);
        assert_eq!(rows[1].item_id, "20000");
        assert_eq!(skipped.get("hk4e"), Some(&1));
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
        assert_eq!(r.skipped.get("business:0"), Some(&1));
        assert_eq!(std::fs::read(&p).unwrap(), before);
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
    }
}
