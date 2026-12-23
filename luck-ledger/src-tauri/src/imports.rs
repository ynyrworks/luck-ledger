//! UIGF v4 與 HoYo.Gacha 資料庫匯入、CSV 匯出（行為對齊 Go 版 import_uigf.go / import_hoyo.go / exportCSV）。
//! 匯入一律先完整解析驗證，通過後才在單一交易內寫入；HoYo 資料庫只讀複本，原檔不會被開啟。

use crate::db::{ImportResult, Store};
use crate::games::{game_of, pool_type_name, GAME_ENDFIELD, GAME_GENSHIN, GAME_HSR, GAME_NTE, GAME_SILVER, GAME_ZZZ};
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
