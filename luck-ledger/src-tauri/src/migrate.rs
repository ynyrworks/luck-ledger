//! 匯入既有 Go 版資料庫：來源一律「複製到暫存資料夾再讀複本」，絕不開啟或修改來源。
//! 複製時一併帶上 -wal（尚未合併的紀錄在裡面）；-shm 不複製，由 SQLite 依 WAL 重建。
//!
//! 支援三種來源結構：
//!   - Go 版 v2（records 表）
//!   - Go 版 v1（遷移前的 pulls 表，含 account_id / kind 欄位）
//!   - 舊 Tauri 版（pulls 表含 uid、沒有 account_id）：需指定終末地帳號，請改用帳號頁的舊版匯入

use crate::db::{has_table, now, sql_err, DbResult, Store};
use crate::games::{endfield_category_of, endfield_tier_of, GAME_ENDFIELD};
use crate::record::parse_time_ms;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// 來源資料庫的暫存複本；離開作用域時刪除。
pub struct ReadOnlyCopy {
    dir: PathBuf,
    pub db: PathBuf,
}

impl ReadOnlyCopy {
    pub fn new(src: &Path) -> DbResult<ReadOnlyCopy> {
        let st = std::fs::metadata(src).map_err(|_| format!("找不到資料庫：{}", src.display()))?;
        if !st.is_file() {
            return Err("指定的路徑不是檔案".into());
        }
        let dir = std::env::temp_dir().join(format!("LuckLedger-import-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).map_err(|e| format!("建立暫存資料夾失敗：{e}"))?;
        let db = dir.join("copy.db");
        let copy = |from: &Path, to: &Path| -> DbResult<()> {
            // 以分享讀取開啟後逐位元組複製（std::fs::copy 在 Windows 用 CopyFileEx，同樣只讀來源）
            std::fs::copy(from, to).map(|_| ()).map_err(|e| format!("複製資料庫失敗（來源可能正被鎖定）：{e}"))
        };
        let out = ReadOnlyCopy { dir, db };
        copy(src, &out.db)?;
        let wal = PathBuf::from(format!("{}-wal", src.display()));
        if wal.is_file() {
            copy(&wal, &PathBuf::from(format!("{}-wal", out.db.display())))?;
        }
        Ok(out)
    }

    pub fn open(&self) -> DbResult<Connection> {
        let c = Connection::open_with_flags(&self.db, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)
            .map_err(|e| format!("無法開啟資料庫複本：{e}"))?;
        c.execute_batch("PRAGMA busy_timeout=5000;").map_err(sql_err)?;
        // 確認真的是 SQLite（會觸發 WAL 合併到複本）
        c.query_row("SELECT COUNT(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0)).map_err(|_| "這不是有效的 SQLite 資料庫".to_string())?;
        Ok(c)
    }
}

impl Drop for ReadOnlyCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    GoV2,
    GoV1,
    Tauri,
    Unknown,
}

fn columns(c: &Connection, table: &str) -> Vec<String> {
    let Ok(mut st) = c.prepare(&format!("PRAGMA table_info({table})")) else { return vec![] };
    st.query_map([], |r| r.get::<_, String>(1)).map(|rows| rows.filter_map(Result::ok).collect()).unwrap_or_default()
}

pub fn detect_kind(c: &Connection) -> SourceKind {
    if has_table(c, "records").unwrap_or(false) && has_table(c, "accounts").unwrap_or(false) {
        return SourceKind::GoV2;
    }
    if has_table(c, "pulls").unwrap_or(false) {
        let cols = columns(c, "pulls");
        if cols.iter().any(|x| x == "account_id") && cols.iter().any(|x| x == "kind") {
            return SourceKind::GoV1;
        }
        if cols.iter().any(|x| x == "pool_type") && cols.iter().any(|x| x == "raw_json") {
            return SourceKind::Tauri;
        }
    }
    SourceKind::Unknown
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub path: String,
    pub size: u64,
    pub modified: String,
    pub has_wal: bool,
    pub icons_dir: Option<String>,
}

/// 只檢查檔案是否存在（不開啟）。
/// 依序檢查可能的舊版資料庫位置（只讀檔案資訊，不開資料庫）。
pub fn candidates(list: Vec<PathBuf>) -> Vec<Candidate> {
    let mut out = vec![];
    let mut seen = std::collections::HashSet::new();
    for p in list {
        let key = p.to_string_lossy().to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        if let Some(c) = describe(&p) {
            out.push(c);
        }
    }
    out
}

pub fn describe(p: &Path) -> Option<Candidate> {
    let st = std::fs::metadata(p).ok()?;
    if !st.is_file() {
        return None;
    }
    let modified = st
        .modified()
        .ok()
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default();
    let icons = p.parent().and_then(|d| d.parent()).map(|d| d.join("cache").join("icons")).filter(|d| d.is_dir());
    Some(Candidate {
        path: p.to_string_lossy().into_owned(),
        size: st.len(),
        modified,
        has_wal: PathBuf::from(format!("{}-wal", p.display())).is_file(),
        icons_dir: icons.map(|d| d.to_string_lossy().into_owned()),
    })
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub kind: Option<SourceKind>,
    pub accounts: BTreeMap<String, i64>,
    pub records: BTreeMap<String, i64>,
}

pub fn preview(path: &Path) -> DbResult<Preview> {
    let copy = ReadOnlyCopy::new(path)?;
    let c = copy.open()?;
    let kind = detect_kind(&c);
    let mut p = Preview { kind: Some(kind.clone()), ..Default::default() };
    match kind {
        SourceKind::GoV2 => {
            let mut st = c.prepare("SELECT a.game, COUNT(DISTINCT a.id), COUNT(r.id) FROM accounts a LEFT JOIN records r ON r.account_id=a.id GROUP BY a.game").map_err(sql_err)?;
            let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))).map_err(sql_err)?;
            for row in rows {
                let (g, a, n) = row.map_err(sql_err)?;
                let g = if g.is_empty() { GAME_ENDFIELD.to_string() } else { g };
                *p.accounts.entry(g.clone()).or_default() += a;
                *p.records.entry(g).or_default() += n;
            }
        }
        SourceKind::GoV1 => {
            let a: i64 = c.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0)).map_err(sql_err)?;
            let n: i64 = c.query_row("SELECT COUNT(*) FROM pulls", [], |r| r.get(0)).map_err(sql_err)?;
            p.accounts.insert(GAME_ENDFIELD.into(), a);
            p.records.insert(GAME_ENDFIELD.into(), n);
        }
        SourceKind::Tauri => {
            let n: i64 = c.query_row("SELECT COUNT(*) FROM pulls", [], |r| r.get(0)).map_err(sql_err)?;
            p.records.insert(GAME_ENDFIELD.into(), n);
        }
        SourceKind::Unknown => {}
    }
    Ok(p)
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct GoImportReport {
    pub kind: Option<SourceKind>,
    pub accounts_added: i64,
    pub accounts_matched: i64,
    pub added: BTreeMap<String, i64>,
    pub skipped: BTreeMap<String, i64>,
    pub icons_copied: i64,
}

struct SrcAccount {
    id: i64,
    game: String,
    server: String,
    uid: String,
    role_id: String,
    nickname: String,
    server_id: String,
    server_name: String,
    cred: Option<Vec<u8>>,
    last_sync: String,
    created_at: String,
    extra: String,
}

/// 把來源帳號對應到目前資料庫：依 UNIQUE(game, uid, role_id) 比對，沒有就新增；有就只補空欄位。
fn map_account(tx: &rusqlite::Transaction, a: &SrcAccount, rep: &mut GoImportReport) -> DbResult<i64> {
    let found: Option<(i64, Option<Vec<u8>>, String, String)> = tx
        .query_row(
            "SELECT id, credential_enc, nickname, last_sync FROM accounts WHERE game=? AND uid=? AND role_id=?",
            params![a.game, a.uid, a.role_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(sql_err)?;
    match found {
        Some((id, cred, nick, last)) => {
            rep.accounts_matched += 1;
            let cred_empty = cred.map(|c| c.is_empty()).unwrap_or(true);
            tx.execute(
                "UPDATE accounts SET
                    credential_enc = CASE WHEN ?1 THEN ?2 ELSE credential_enc END,
                    nickname = CASE WHEN ?3 = '' THEN ?4 ELSE nickname END,
                    last_sync = CASE WHEN ?5 < ?6 THEN ?6 ELSE last_sync END,
                    extra_json = CASE WHEN extra_json = '' THEN ?7 ELSE extra_json END
                 WHERE id = ?8",
                params![cred_empty && a.cred.as_ref().map(|c| !c.is_empty()).unwrap_or(false), a.cred, nick, a.nickname, last, a.last_sync, a.extra, id],
            )
            .map_err(sql_err)?;
            Ok(id)
        }
        None => {
            rep.accounts_added += 1;
            tx.execute(
                "INSERT INTO accounts(game, server, uid, role_id, nickname, server_id, server_name, credential_enc, last_sync, created_at, extra_json)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?)",
                params![a.game, a.server, a.uid, a.role_id, a.nickname, a.server_id, a.server_name, a.cred, a.last_sync, if a.created_at.is_empty() { now() } else { a.created_at.clone() }, a.extra],
            )
            .map_err(sql_err)?;
            Ok(tx.last_insert_rowid())
        }
    }
}

/// 匯入 Go 版資料庫。progress(done, total)；cancel 為 true 時整批取消（交易回滾）。
pub fn import_go_db(store: &Store, path: &Path, cancel: &AtomicBool, progress: &dyn Fn(i64, i64)) -> DbResult<GoImportReport> {
    let copy = ReadOnlyCopy::new(path)?;
    let src = copy.open()?;
    let kind = detect_kind(&src);
    let mut rep = GoImportReport { kind: Some(kind.clone()), ..Default::default() };
    match kind {
        SourceKind::Tauri => return Err("這是舊 Tauri 版的資料庫，請到「終末地 → 帳號與匯入」選擇要匯入的帳號後再匯入".into()),
        SourceKind::Unknown => return Err("無法辨識這個資料庫的格式（不是 Go 版抽卡統計資料庫）".into()),
        _ => {}
    }
    let v2 = kind == SourceKind::GoV2;
    let accounts: Vec<SrcAccount> = {
        let q = if v2 {
            "SELECT id, game, server, uid, role_id, nickname, server_id, server_name, credential_enc, last_sync, created_at, extra_json FROM accounts ORDER BY id"
        } else {
            "SELECT id, '', provider, uid, role_id, nickname, server_id, server_name, token_enc, last_sync, created_at, '' FROM accounts ORDER BY id"
        };
        let mut st = src.prepare(q).map_err(sql_err)?;
        let rows = st
            .query_map([], |r| {
                Ok(SrcAccount {
                    id: r.get(0)?,
                    game: { let g: String = r.get(1)?; if g.is_empty() { GAME_ENDFIELD.into() } else { g } },
                    server: r.get(2)?,
                    uid: r.get(3)?,
                    role_id: r.get(4)?,
                    nickname: r.get(5)?,
                    server_id: r.get(6)?,
                    server_name: r.get(7)?,
                    cred: r.get(8)?,
                    last_sync: r.get(9)?,
                    created_at: r.get(10)?,
                    extra: r.get(11)?,
                })
            })
            .map_err(sql_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)?
    };
    let total: i64 = if v2 {
        src.query_row("SELECT COUNT(*) FROM records", [], |r| r.get(0)).map_err(sql_err)?
    } else {
        src.query_row("SELECT COUNT(*) FROM pulls", [], |r| r.get(0)).map_err(sql_err)?
    };
    progress(0, total);

    let mut conn = store.conn();
    let tx = conn.transaction().map_err(sql_err)?;
    let mut map = std::collections::HashMap::new();
    let mut game_of_acc = std::collections::HashMap::new();
    for a in &accounts {
        let id = map_account(&tx, a, &mut rep)?;
        map.insert(a.id, id);
        game_of_acc.insert(a.id, a.game.clone());
    }
    {
        let mut ins = tx
            .prepare(
                "INSERT OR IGNORE INTO records(account_id, category, native_type, pool_id, pool_name, record_id, item_id, item_name, item_type,
                 rank_raw, tier, count, is_free, is_new, is_gift, time_ms, time_raw, lang, source, raw_json, extra_json)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            )
            .map_err(sql_err)?;
        let q = if v2 {
            "SELECT account_id, category, native_type, pool_id, pool_name, record_id, item_id, item_name, item_type, rank_raw, tier, count,
             is_free, is_new, is_gift, time_ms, time_raw, lang, source, raw_json, extra_json FROM records ORDER BY id"
        } else {
            "SELECT account_id, kind, pool_type, pool_id, pool_name, seq_id, item_id, item_name, '', rarity, 0, 1,
             is_free, is_new, gift, 0, gacha_ts, '', 'api', raw_json, '' FROM pulls ORDER BY id"
        };
        let mut st = src.prepare(q).map_err(sql_err)?;
        let mut rows = st.query([]).map_err(sql_err)?;
        let mut done = 0i64;
        while let Some(r) = rows.next().map_err(sql_err)? {
            if cancel.load(Ordering::Relaxed) {
                return Err("已取消，沒有寫入任何資料".into());
            }
            let src_acc: i64 = r.get(0).map_err(sql_err)?;
            let Some(acc) = map.get(&src_acc) else { done += 1; continue };
            let game = game_of_acc.get(&src_acc).cloned().unwrap_or_else(|| GAME_ENDFIELD.into());
            let mut category: String = r.get(1).map_err(sql_err)?;
            let native: String = r.get(2).map_err(sql_err)?;
            let rank: i64 = r.get(9).map_err(sql_err)?;
            let mut tier: i64 = r.get(10).map_err(sql_err)?;
            let mut time_ms: i64 = r.get(15).map_err(sql_err)?;
            let time_raw: String = r.get(16).map_err(sql_err)?;
            if !v2 {
                // v1：kind → category，與 Go 版遷移相同
                category = endfield_category_of(&category, &native);
                tier = endfield_tier_of(rank as i32) as i64;
                time_ms = parse_time_ms(&time_raw);
            }
            let n = ins
                .execute(params![
                    acc,
                    category,
                    native,
                    r.get::<_, String>(3).map_err(sql_err)?,
                    r.get::<_, String>(4).map_err(sql_err)?,
                    r.get::<_, String>(5).map_err(sql_err)?,
                    r.get::<_, String>(6).map_err(sql_err)?,
                    r.get::<_, String>(7).map_err(sql_err)?,
                    r.get::<_, String>(8).map_err(sql_err)?,
                    rank,
                    tier,
                    r.get::<_, i64>(11).map_err(sql_err)?,
                    r.get::<_, i64>(12).map_err(sql_err)?,
                    r.get::<_, i64>(13).map_err(sql_err)?,
                    r.get::<_, i64>(14).map_err(sql_err)?,
                    time_ms,
                    time_raw,
                    r.get::<_, String>(17).map_err(sql_err)?,
                    r.get::<_, String>(18).map_err(sql_err)?,
                    r.get::<_, String>(19).map_err(sql_err)?,
                    r.get::<_, String>(20).map_err(sql_err)?,
                ])
                .map_err(sql_err)?;
            if n > 0 {
                *rep.added.entry(game).or_default() += 1;
            } else {
                *rep.skipped.entry(game).or_default() += 1;
            }
            done += 1;
            if done % 500 == 0 {
                progress(done, total);
            }
        }
        progress(done, total);
    }
    tx.commit().map_err(sql_err)?;
    Ok(rep)
}

/// 複製 Go 版的圖片快取（cache\icons\<遊戲>\），只複製安全檔名、不覆蓋已存在的檔案。
pub fn copy_icons(from: &Path, to: &Path) -> i64 {
    let safe = regex::Regex::new(r"^[A-Za-z0-9_.-]{1,80}$").unwrap();
    let mut n = 0;
    for g in crate::games::GAME_ORDER {
        let sd = from.join(g);
        let Ok(rd) = std::fs::read_dir(&sd) else { continue };
        let dd = to.join(g);
        if std::fs::create_dir_all(&dd).is_err() {
            continue;
        }
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !safe.is_match(&name) || !e.path().is_file() {
                continue;
            }
            let dst = dd.join(&name);
            if dst.exists() && name != "index.json" {
                continue;
            }
            if std::fs::copy(e.path(), &dst).is_ok() {
                n += 1;
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::temp_store;

    const OLD_SCHEMA: &str = "
CREATE TABLE accounts (
	id INTEGER PRIMARY KEY AUTOINCREMENT, provider TEXT NOT NULL, uid TEXT NOT NULL DEFAULT '',
	role_id TEXT NOT NULL, nickname TEXT NOT NULL DEFAULT '', server_id TEXT NOT NULL DEFAULT '',
	server_name TEXT NOT NULL DEFAULT '', token_enc BLOB, last_sync TEXT NOT NULL DEFAULT '',
	created_at TEXT NOT NULL, UNIQUE(provider, role_id));
CREATE TABLE pulls (
	id INTEGER PRIMARY KEY AUTOINCREMENT,
	account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
	kind TEXT NOT NULL, pool_type TEXT NOT NULL DEFAULT '', pool_id TEXT NOT NULL DEFAULT '',
	pool_name TEXT NOT NULL DEFAULT '', seq_id TEXT NOT NULL, item_id TEXT NOT NULL DEFAULT '',
	item_name TEXT NOT NULL DEFAULT '', rarity INTEGER NOT NULL DEFAULT 0, is_free INTEGER NOT NULL DEFAULT 0,
	is_new INTEGER NOT NULL DEFAULT 0, gift INTEGER NOT NULL DEFAULT 0, gacha_ts TEXT NOT NULL DEFAULT '',
	raw_json TEXT NOT NULL DEFAULT '', UNIQUE(account_id, kind, pool_type, seq_id));";

    fn hash(p: &Path) -> Vec<u8> {
        std::fs::read(p).unwrap_or_default()
    }

    /// 建立一個仍在 WAL 中、尚未 checkpoint 的來源（連線保持開啟）。
    fn wal_source(dir: &Path, v2: bool) -> (PathBuf, Connection) {
        let p = dir.join("src.db");
        let c = Connection::open(&p).unwrap();
        c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;").unwrap();
        if v2 {
            c.execute_batch(crate::db::SCHEMA_V2).unwrap();
            c.execute_batch("PRAGMA user_version=2;").unwrap();
            c.execute("INSERT INTO accounts(game, server, uid, role_id, nickname, created_at, credential_enc) VALUES('endfield','gryphline','u','r','甲','2026-01-01',X'0102')", []).unwrap();
            c.execute("INSERT INTO accounts(game, server, uid, role_id, created_at) VALUES('zzz','','z','z','2026-01-01')", []).unwrap();
            for i in 0..5 {
                c.execute("INSERT INTO records(account_id, category, native_type, record_id, item_name, rank_raw, tier) VALUES(1,'special','E_CharacterGachaPoolType_Special',?,'x',6,3)", [i.to_string()]).unwrap();
            }
            c.execute("INSERT INTO records(account_id, category, native_type, record_id, item_name, rank_raw, tier) VALUES(2,'special','2','100','y',4,3)", []).unwrap();
        } else {
            c.execute_batch(OLD_SCHEMA).unwrap();
            c.execute("INSERT INTO accounts(provider, uid, role_id, created_at) VALUES('gryphline','u','r','2026-01-01')", []).unwrap();
            for i in 0..3 {
                c.execute("INSERT INTO pulls(account_id, kind, pool_type, seq_id, item_name, rarity, gacha_ts, raw_json) VALUES(1,'weapon','weapon_special',?,'w',6,'1700000000000','{}')", [i.to_string()]).unwrap();
            }
        }
        (p, c)
    }

    #[test]
    fn go_v2_from_wal_is_read_only_and_dedups() {
        let dir = tempfile::tempdir().unwrap();
        let (p, keep) = wal_source(dir.path(), true);
        let wal = PathBuf::from(format!("{}-wal", p.display()));
        assert!(wal.is_file() && std::fs::metadata(&wal).unwrap().len() > 0, "資料應還在 WAL");
        let (h1, h2) = (hash(&p), hash(&wal));
        let (_d, s) = temp_store();
        let none = AtomicBool::new(false);
        let rep = import_go_db(&s, &p, &none, &|_, _| {}).unwrap();
        assert_eq!(rep.kind, Some(SourceKind::GoV2));
        assert_eq!(rep.added["endfield"], 5);
        assert_eq!(rep.added["zzz"], 1);
        assert_eq!(rep.accounts_added, 2);
        assert_eq!(hash(&p), h1, "來源主檔不可變動");
        assert_eq!(hash(&wal), h2, "來源 -wal 不可變動");
        let again = import_go_db(&s, &p, &none, &|_, _| {}).unwrap();
        assert!(again.added.is_empty());
        assert_eq!(again.skipped["endfield"], 5);
        assert_eq!(again.accounts_matched, 2);
        assert_eq!(s.record_count().unwrap(), 6);
        let accs = s.accounts().unwrap();
        assert!(accs.iter().any(|a| a.has_token && a.nickname == "甲"));
        drop(keep);
    }

    #[test]
    fn go_v1_and_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let (p, keep) = wal_source(dir.path(), false);
        let (_d, s) = temp_store();
        let yes = AtomicBool::new(true);
        assert!(import_go_db(&s, &p, &yes, &|_, _| {}).is_err());
        assert_eq!(s.record_count().unwrap(), 0, "取消後不寫入");
        assert!(s.accounts().unwrap().is_empty(), "取消後不留帳號");
        let none = AtomicBool::new(false);
        let rep = import_go_db(&s, &p, &none, &|_, _| {}).unwrap();
        assert_eq!(rep.kind, Some(SourceKind::GoV1));
        assert_eq!(rep.added["endfield"], 3);
        let acc = &s.accounts().unwrap()[0];
        let recs = s.pulls(acc.id, "").unwrap();
        assert_eq!(recs[0].category, "weapon");
        assert_eq!(recs[0].tier, 3);
        assert_eq!(recs[0].time_ms, 1_700_000_000_000);
        let pv = preview(&p).unwrap();
        assert_eq!(pv.records["endfield"], 3);
        drop(keep);
    }

    #[test]
    fn tauri_legacy_is_redirected() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("old.db");
        let c = Connection::open(&p).unwrap();
        c.execute_batch("CREATE TABLE pulls(uid TEXT, pool_type TEXT, seq_id TEXT, raw_json TEXT);").unwrap();
        c.execute("INSERT INTO pulls VALUES('u','character_special','5','{\"charName\":\"甲\",\"rarity\":6,\"seqId\":\"5\",\"poolId\":\"p\"}')", []).unwrap();
        drop(c);
        let (_d, s) = temp_store();
        let none = AtomicBool::new(false);
        assert!(import_go_db(&s, &p, &none, &|_, _| {}).unwrap_err().contains("Tauri"));
        let a = crate::db::Account { provider: "gryphline".into(), uid: "u".into(), role_id: "r".into(), ..Default::default() };
        let id = s.upsert_endfield_account(&a, "").unwrap();
        assert_eq!(s.import_tauri_legacy(id, &p).unwrap(), 1);
        assert_eq!(s.import_tauri_legacy(id, &p).unwrap(), 0);
        let recs = s.pulls(id, "").unwrap();
        assert_eq!(recs[0].pool_type, "E_CharacterGachaPoolType_Special");
    }
}
