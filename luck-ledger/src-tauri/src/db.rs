//! 本機資料庫（SQLite，WAL）。資料表與 Go 版 v2 相同（accounts / records），
//! 所以 Go 版資料可直接逐列複製進來；去重靠 UNIQUE(account_id, native_type, record_id)。

use crate::games::{self, endfield_category_of, endfield_tier_of, game_of, kind_of, pool_type_name, GAME_ENDFIELD, GAME_SILVER};
use crate::record::{parse_time_ms, ImportRow, Record};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

pub const SCHEMA_VERSION: i32 = 2;

pub const SCHEMA_V2: &str = r#"
CREATE TABLE IF NOT EXISTS accounts (
	id             INTEGER PRIMARY KEY AUTOINCREMENT,
	game           TEXT NOT NULL,
	server         TEXT NOT NULL DEFAULT '',
	uid            TEXT NOT NULL DEFAULT '',
	role_id        TEXT NOT NULL DEFAULT '',
	nickname       TEXT NOT NULL DEFAULT '',
	server_id      TEXT NOT NULL DEFAULT '',
	server_name    TEXT NOT NULL DEFAULT '',
	credential_enc BLOB,
	last_sync      TEXT NOT NULL DEFAULT '',
	created_at     TEXT NOT NULL,
	extra_json     TEXT NOT NULL DEFAULT '',
	UNIQUE(game, uid, role_id)
);
CREATE TABLE IF NOT EXISTS records (
	id          INTEGER PRIMARY KEY AUTOINCREMENT,
	account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
	category    TEXT NOT NULL DEFAULT '',
	native_type TEXT NOT NULL DEFAULT '',
	pool_id     TEXT NOT NULL DEFAULT '',
	pool_name   TEXT NOT NULL DEFAULT '',
	record_id   TEXT NOT NULL,
	item_id     TEXT NOT NULL DEFAULT '',
	item_name   TEXT NOT NULL DEFAULT '',
	item_type   TEXT NOT NULL DEFAULT '',
	rank_raw    INTEGER NOT NULL DEFAULT 0,
	tier        INTEGER NOT NULL DEFAULT 0,
	count       INTEGER NOT NULL DEFAULT 1,
	is_free     INTEGER NOT NULL DEFAULT 0,
	is_new      INTEGER NOT NULL DEFAULT 0,
	is_gift     INTEGER NOT NULL DEFAULT 0,
	time_ms     INTEGER NOT NULL DEFAULT 0,
	time_raw    TEXT NOT NULL DEFAULT '',
	lang        TEXT NOT NULL DEFAULT '',
	source      TEXT NOT NULL DEFAULT '',
	raw_json    TEXT NOT NULL DEFAULT '',
	extra_json  TEXT NOT NULL DEFAULT '',
	UNIQUE(account_id, native_type, record_id)
);
CREATE INDEX IF NOT EXISTS idx_records_acc ON records(account_id, native_type);
"#;

/// 0.5.1 加的表：白銀之城「紀錄從第一抽開始」的記號。每次開啟都 CREATE IF NOT EXISTS，不升 user_version，
/// 0.5.0 仍能開同一個資料庫（它不認得這張表，也不會動它）；刪帳號時跟著刪除（外鍵 CASCADE）。
/// first_record_id／first_time_ms 是當時最早一筆，使用時要和資料庫現在最早一筆一致才算數。
pub const SILVER_START_TABLE: &str = r#"
CREATE TABLE IF NOT EXISTS silver_start (
	account_id      INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
	native_type     TEXT NOT NULL,
	first_record_id TEXT NOT NULL,
	first_time_ms   INTEGER NOT NULL,
	marked_at       TEXT NOT NULL,
	PRIMARY KEY(account_id, native_type)
);
"#;

/// 白銀之城各卡池的起點記號：native_type → (最早一筆 record_id, 最早一筆 time_ms)。
pub type SilverStarts = HashMap<String, (String, i64)>;

pub type DbResult<T> = Result<T, String>;

pub fn sql_err(e: rusqlite::Error) -> String {
    format!("資料庫錯誤：{e}")
}

pub fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: i64,
    pub game: String,
    pub provider: String,
    pub uid: String,
    pub role_id: String,
    pub nickname: String,
    pub server_id: String,
    pub server_name: String,
    pub has_token: bool,
    pub last_sync: String,
    pub pull_count: i64,
    #[serde(skip)]
    pub token_enc: Vec<u8>,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct ImportResult {
    pub added: BTreeMap<String, i64>,
    pub skipped: BTreeMap<String, i64>,
}

pub struct Store {
    conn: Mutex<Connection>,
    pub path: PathBuf,
}

const ACCOUNT_COLS: &str = "a.id, a.game, a.server, a.uid, a.role_id, a.nickname, a.server_id, a.server_name, a.credential_enc, a.last_sync,
	(SELECT COUNT(*) FROM records p WHERE p.account_id = a.id)";

fn scan_account(row: &rusqlite::Row) -> rusqlite::Result<Account> {
    let enc: Option<Vec<u8>> = row.get(8)?;
    let enc = enc.unwrap_or_default();
    Ok(Account {
        id: row.get(0)?,
        game: row.get(1)?,
        provider: row.get(2)?,
        uid: row.get(3)?,
        role_id: row.get(4)?,
        nickname: row.get(5)?,
        server_id: row.get(6)?,
        server_name: row.get(7)?,
        has_token: !enc.is_empty(),
        token_enc: enc,
        last_sync: row.get(9)?,
        pull_count: row.get(10)?,
    })
}

pub fn has_table(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?", [name], |r| r.get(0))?;
    Ok(n > 0)
}

impl Store {
    pub fn open(path: &Path) -> DbResult<Store> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("無法建立資料夾：{e}"))?;
        }
        let conn = Connection::open(path).map_err(sql_err)?;
        conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA busy_timeout=5000;").map_err(sql_err)?;
        let ver: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(sql_err)?;
        if ver < SCHEMA_VERSION {
            if has_table(&conn, "pulls").map_err(sql_err)? {
                return Err("這個資料庫是舊格式，請改用「匯入 Go 版資料庫」，本程式不直接改寫舊資料庫".into());
            }
            conn.execute_batch(&format!("BEGIN; {SCHEMA_V2} PRAGMA user_version={SCHEMA_VERSION}; COMMIT;")).map_err(sql_err)?;
        }
        conn.execute_batch(SILVER_START_TABLE).map_err(sql_err)?;
        Ok(Store { conn: Mutex::new(conn), path: path.to_path_buf() })
    }

    /// 把整個資料庫複製成一份獨立的檔案（一致的快照；程式更新前用）。
    pub fn backup_to(&self, dest: &Path) -> DbResult<()> {
        let _ = std::fs::remove_file(dest);
        self.conn().execute("VACUUM INTO ?", [dest.to_string_lossy()]).map_err(sql_err)?;
        Ok(())
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn accounts(&self) -> DbResult<Vec<Account>> {
        let c = self.conn();
        let mut st = c.prepare(&format!("SELECT {ACCOUNT_COLS} FROM accounts a ORDER BY a.id")).map_err(sql_err)?;
        let rows = st.query_map([], scan_account).map_err(sql_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
    }

    pub fn account(&self, id: i64) -> DbResult<Account> {
        let c = self.conn();
        c.query_row(&format!("SELECT {ACCOUNT_COLS} FROM accounts a WHERE a.id=?"), [id], scan_account)
            .optional()
            .map_err(sql_err)?
            .ok_or_else(|| "找不到帳號".to_string())
    }

    /// 終末地：依 (game, server, role_id) 新增或更新；token 為空則保留舊值。
    pub fn upsert_endfield_account(&self, a: &Account, account_token: &str) -> DbResult<i64> {
        let enc: Option<Vec<u8>> = if account_token.is_empty() { None } else { Some(crate::dpapi::protect(account_token.as_bytes())?) };
        let c = self.conn();
        let id: Option<i64> = c
            .query_row("SELECT id FROM accounts WHERE game=? AND server=? AND role_id=?", params![GAME_ENDFIELD, a.provider, a.role_id], |r| r.get(0))
            .optional()
            .map_err(sql_err)?;
        match id {
            None => {
                c.execute(
                    "INSERT INTO accounts(game, server, uid, role_id, nickname, server_id, server_name, credential_enc, created_at) VALUES(?,?,?,?,?,?,?,?,?)",
                    params![GAME_ENDFIELD, a.provider, a.uid, a.role_id, a.nickname, a.server_id, a.server_name, enc, now()],
                )
                .map_err(sql_err)?;
                Ok(c.last_insert_rowid())
            }
            Some(id) => {
                c.execute(
                    "UPDATE accounts SET
                        uid = CASE WHEN ?1 <> '' THEN ?1 ELSE uid END,
                        nickname = CASE WHEN ?2 <> '' THEN ?2 ELSE nickname END,
                        server_id = CASE WHEN ?3 <> '' THEN ?3 ELSE server_id END,
                        server_name = CASE WHEN ?4 <> '' THEN ?4 ELSE server_name END,
                        credential_enc = COALESCE(?5, credential_enc)
                     WHERE id=?6",
                    params![a.uid, a.nickname, a.server_id, a.server_name, enc, id],
                )
                .map_err(sql_err)?;
                Ok(id)
            }
        }
    }

    /// 找出或建立 (game, uid) 帳號；與匯入用同一組比對條件，同步與匯入會進同一個帳號。
    pub fn ensure_account(&self, game: &str, uid: &str) -> DbResult<i64> {
        let uid = uid.trim();
        if uid.is_empty() {
            return Err("沒有 uid，無法建立帳號".into());
        }
        let c = self.conn();
        let found: Option<i64> = c
            .query_row("SELECT id FROM accounts WHERE game=? AND uid=? AND role_id=? AND server=''", params![game, uid, uid], |x| x.get(0))
            .optional()
            .map_err(sql_err)?;
        if let Some(id) = found {
            return Ok(id);
        }
        c.execute("INSERT INTO accounts(game, server, uid, role_id, created_at) VALUES(?,?,?,?,?)", params![game, "", uid, uid, now()]).map_err(sql_err)?;
        Ok(c.last_insert_rowid())
    }

    /// 找出或建立 (game, server, uid) 帳號：同一款遊戲不同伺服器（明日方舟日／英／韓服）分開存。
    pub fn ensure_server_account(&self, game: &str, server: &str, uid: &str) -> DbResult<i64> {
        let uid = uid.trim();
        if uid.is_empty() || server.is_empty() {
            return Err("沒有 uid 或伺服器，無法建立帳號".into());
        }
        let c = self.conn();
        let found: Option<i64> = c
            .query_row("SELECT id FROM accounts WHERE game=? AND uid=? AND role_id=? AND server=?", params![game, uid, server, server], |x| x.get(0))
            .optional()
            .map_err(sql_err)?;
        if let Some(id) = found {
            return Ok(id);
        }
        // role_id 放伺服器代號：UNIQUE(game, uid, role_id) 讓不同伺服器的同一個 uid 各自一個帳號
        c.execute("INSERT INTO accounts(game, server, uid, role_id, created_at) VALUES(?,?,?,?,?)", params![game, server, uid, server, now()]).map_err(sql_err)?;
        Ok(c.last_insert_rowid())
    }

    /// 保存（DPAPI 加密）或清除帳號 token。
    pub fn set_token(&self, id: i64, account_token: &str) -> DbResult<()> {
        let enc: Option<Vec<u8>> = if account_token.is_empty() { None } else { Some(crate::dpapi::protect(account_token.as_bytes())?) };
        self.conn().execute("UPDATE accounts SET credential_enc = COALESCE(?, credential_enc) WHERE id=?", params![enc, id]).map_err(sql_err)?;
        Ok(())
    }

    pub fn account_token(&self, a: &Account) -> DbResult<String> {
        let b = crate::dpapi::unprotect(&a.token_enc)?;
        String::from_utf8(b).map_err(|_| "已保存的帳號 token 格式錯誤".to_string())
    }

    pub fn clear_token(&self, id: i64) -> DbResult<()> {
        self.conn().execute("UPDATE accounts SET credential_enc = NULL WHERE id=?", [id]).map_err(sql_err)?;
        Ok(())
    }

    pub fn delete_account(&self, id: i64) -> DbResult<()> {
        self.conn().execute("DELETE FROM accounts WHERE id=?", [id]).map_err(sql_err)?;
        Ok(())
    }

    /// 白銀之城：官方讀取或逐頁匯入完整讀到最後一頁後呼叫，替該帳號與卡池記下「紀錄從第一抽開始」。
    /// 只有在這次讀到的最早一筆（first_*）還在安全天數內、就是資料庫裡這個卡池現在最早的一筆，
    /// 而且卡池的紀錄全部來自官方紀錄頁時才記；回傳有沒有記下。沒有記下時不動原本的記號。
    pub fn mark_silver_start(&self, uid: &str, native_type: &str, first_record_id: &str, first_time_ms: i64, now_ms: i64) -> DbResult<bool> {
        use crate::rating::{SILVER_OFFICIAL_SOURCES, SILVER_SAFE_DAYS};
        if first_time_ms <= 0 || first_time_ms < now_ms - SILVER_SAFE_DAYS * 86_400_000 {
            return Ok(false);
        }
        let c = self.conn();
        let id: Option<i64> = c
            .query_row("SELECT id FROM accounts WHERE game=? AND uid=? AND role_id=? AND server=''", params![GAME_SILVER, uid, uid], |x| x.get(0))
            .optional()
            .map_err(sql_err)?;
        let Some(id) = id else { return Ok(false) };
        let first: Option<(String, i64)> = c
            .query_row(
                "SELECT record_id, time_ms FROM records WHERE account_id=? AND native_type=? ORDER BY length(record_id), record_id LIMIT 1",
                params![id, native_type],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )
            .optional()
            .map_err(sql_err)?;
        if first != Some((first_record_id.to_string(), first_time_ms)) {
            return Ok(false);
        }
        let others: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM records WHERE account_id=? AND native_type=? AND source NOT IN (?, ?)",
                params![id, native_type, SILVER_OFFICIAL_SOURCES[0], SILVER_OFFICIAL_SOURCES[1]],
                |x| x.get(0),
            )
            .map_err(sql_err)?;
        if others > 0 {
            return Ok(false);
        }
        c.execute(
            "INSERT OR REPLACE INTO silver_start(account_id, native_type, first_record_id, first_time_ms, marked_at) VALUES(?,?,?,?,?)",
            params![id, native_type, first_record_id, first_time_ms, now()],
        )
        .map_err(sql_err)?;
        Ok(true)
    }

    /// 帳號的白銀之城起點記號（沒有就是空的）。
    pub fn silver_starts(&self, account_id: i64) -> DbResult<SilverStarts> {
        let c = self.conn();
        let mut st = c.prepare("SELECT native_type, first_record_id, first_time_ms FROM silver_start WHERE account_id=?").map_err(sql_err)?;
        let rows = st.query_map([account_id], |x| Ok((x.get::<_, String>(0)?, (x.get::<_, String>(1)?, x.get::<_, i64>(2)?)))).map_err(sql_err)?;
        rows.collect::<Result<SilverStarts, _>>().map_err(sql_err)
    }

    pub fn set_nickname(&self, id: i64, nickname: &str) -> DbResult<()> {
        let n = nickname.trim();
        if n.chars().count() > 40 {
            return Err("名稱請在 40 字以內".into());
        }
        self.conn().execute("UPDATE accounts SET nickname=? WHERE id=?", params![n, id]).map_err(sql_err)?;
        Ok(())
    }

    pub fn account_extra(&self, id: i64, key: &str) -> DbResult<String> {
        let raw: String = self.conn().query_row("SELECT extra_json FROM accounts WHERE id=?", [id], |r| r.get(0)).map_err(sql_err)?;
        if raw.is_empty() {
            return Ok(String::new());
        }
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
        Ok(v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string())
    }

    pub fn set_account_extra(&self, id: i64, key: &str, val: &str) -> DbResult<()> {
        let c = self.conn();
        let raw: String = c.query_row("SELECT extra_json FROM accounts WHERE id=?", [id], |r| r.get(0)).map_err(sql_err)?;
        let mut m: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&raw).unwrap_or_default();
        m.insert(key.into(), serde_json::Value::String(val.into()));
        let s = serde_json::to_string(&m).unwrap_or_default();
        c.execute("UPDATE accounts SET extra_json=? WHERE id=?", params![s, id]).map_err(sql_err)?;
        Ok(())
    }

    pub fn touch_sync(&self, id: i64) -> DbResult<()> {
        self.conn().execute("UPDATE accounts SET last_sync=? WHERE id=?", params![now(), id]).map_err(sql_err)?;
        Ok(())
    }

    pub fn known_seqs(&self, acc: i64, native: &str) -> DbResult<HashSet<String>> {
        let c = self.conn();
        let mut st = c.prepare("SELECT record_id FROM records WHERE account_id=? AND native_type=?").map_err(sql_err)?;
        let rows = st.query_map(params![acc, native], |r| r.get::<_, String>(0)).map_err(sql_err)?;
        rows.collect::<Result<HashSet<_>, _>>().map_err(sql_err)
    }

    /// 終末地 API 紀錄：INSERT OR IGNORE，回傳實際新增筆數。
    pub fn insert_endfield_records(&self, acc: i64, recs: &[Record], source: &str) -> DbResult<i64> {
        let mut c = self.conn();
        let tx = c.transaction().map_err(sql_err)?;
        let mut n = 0;
        {
            let mut st = tx
                .prepare(
                    "INSERT OR IGNORE INTO records
                (account_id, category, native_type, pool_id, pool_name, record_id, item_id, item_name,
                 rank_raw, tier, count, is_free, is_new, is_gift, time_ms, time_raw, source, raw_json)
                VALUES(?,?,?,?,?,?,?,?,?,?,1,?,?,?,?,?,?,?)",
                )
                .map_err(sql_err)?;
            for r in recs {
                n += st
                    .execute(params![
                        acc,
                        endfield_category_of(&r.kind, &r.pool_type),
                        r.pool_type,
                        r.pool_id,
                        r.pool_name,
                        r.seq_id,
                        r.item_id,
                        r.item_name,
                        r.rarity,
                        endfield_tier_of(r.rarity),
                        r.is_free as i32,
                        r.is_new as i32,
                        r.gift as i32,
                        parse_time_ms(&r.gacha_ts),
                        r.gacha_ts,
                        source,
                        r.raw
                    ])
                    .map_err(sql_err)? as i64;
            }
        }
        tx.commit().map_err(sql_err)?;
        Ok(n)
    }

    /// 單一交易內為每個 (game, uid) 建帳號並 INSERT OR IGNORE；失敗全部不寫。
    pub fn import_rows(&self, rows: &[ImportRow], source: &str, res: &mut ImportResult) -> DbResult<()> {
        let mut c = self.conn();
        let tx = c.transaction().map_err(sql_err)?;
        let mut acc_ids: HashMap<String, i64> = HashMap::new();
        let mut added: BTreeMap<String, i64> = BTreeMap::new();
        {
            let mut st = tx
                .prepare(
                    "INSERT OR IGNORE INTO records
                (account_id, category, native_type, pool_id, record_id, item_id, item_name, item_type,
                 rank_raw, tier, count, time_ms, time_raw, lang, source, raw_json)
                VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                )
                .map_err(sql_err)?;
            for r in rows {
                let key = format!("{}\x00{}", r.game, r.uid);
                let id = match acc_ids.get(&key) {
                    Some(id) => *id,
                    None => {
                        let found: Option<i64> = tx
                            .query_row("SELECT id FROM accounts WHERE game=? AND uid=? AND role_id=? AND server=''", params![r.game, r.uid, r.uid], |x| x.get(0))
                            .optional()
                            .map_err(sql_err)?;
                        let id = match found {
                            Some(id) => id,
                            None => {
                                tx.execute("INSERT INTO accounts(game, server, uid, role_id, created_at) VALUES(?,?,?,?,?)", params![r.game, "", r.uid, r.uid, now()])
                                    .map_err(sql_err)?;
                                tx.last_insert_rowid()
                            }
                        };
                        acc_ids.insert(key, id);
                        id
                    }
                };
                let g = game_of(&r.game).ok_or_else(|| format!("未知的遊戲：{}", r.game))?;
                let cat = g.category(&r.native_type).map(|c| c.category.to_string()).unwrap_or_else(|| r.native_type.clone());
                let n = st
                    .execute(params![
                        id,
                        cat,
                        r.native_type,
                        r.pool_id,
                        r.record_id,
                        stable_item_id(&r.game, r),
                        r.name,
                        r.item_type,
                        r.rank,
                        g.tier_of_rank(r.rank),
                        r.count,
                        r.time_ms,
                        r.time_raw,
                        r.lang,
                        source,
                        r.raw
                    ])
                    .map_err(sql_err)?;
                if n > 0 {
                    *added.entry(r.game.clone()).or_default() += 1;
                } else if r.game == GAME_SILVER {
                    // 手填序號或社群備份的陣列位置可能重用，避免靜默合併不同結果。
                    // 物品用穩定識別比對：同一抽換成另一種語系重新讀到（英文→繁中）仍算同一筆。
                    let (old_id, old_name, same_rest): (String, String, bool) = tx
                        .query_row(
                            "SELECT item_id, item_name, rank_raw=? AND time_raw=? AND item_type=? FROM records WHERE account_id=? AND native_type=? AND record_id=?",
                            params![r.rank, r.time_raw, r.item_type, id, r.native_type, r.record_id],
                            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
                        )
                        .map_err(sql_err)?;
                    let same = same_rest && crate::silver_names::identity(&old_id, &old_name) == crate::silver_names::identity(&r.item_id, &r.name);
                    if !same {
                        return Err(format!("{} 第 {} 抽與已有紀錄衝突，本次未寫入，請核對帳號與序號", pool_type_name(&r.game, &r.native_type), r.record_id));
                    }
                }
            }
        }
        tx.commit().map_err(sql_err)?;
        for (g, n) in added {
            *res.added.entry(g).or_default() += n;
        }
        Ok(())
    }

    /// 同步列寫入指定帳號（只新增，不更新、不刪除）。
    pub fn insert_sync_rows(&self, acc: i64, game: &str, rows: &[ImportRow], source: &str) -> DbResult<i64> {
        let g = game_of(game).ok_or("未知的遊戲")?;
        let mut c = self.conn();
        let tx = c.transaction().map_err(sql_err)?;
        let mut n = 0;
        {
            let mut st = tx
                .prepare(
                    "INSERT OR IGNORE INTO records
                (account_id, category, native_type, pool_id, record_id, item_id, item_name, item_type,
                 rank_raw, tier, count, time_ms, time_raw, lang, source, raw_json)
                VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                )
                .map_err(sql_err)?;
            for r in rows {
                let cat = g.category(&r.native_type).map(|c| c.category.to_string()).unwrap_or_else(|| r.native_type.clone());
                n += st
                    .execute(params![
                        acc, cat, r.native_type, r.pool_id, r.record_id, stable_item_id(game, r), r.name, r.item_type, r.rank,
                        g.tier_of_rank(r.rank), r.count, r.time_ms, r.time_raw, r.lang, source, r.raw
                    ])
                    .map_err(sql_err)? as i64;
            }
        }
        tx.commit().map_err(sql_err)?;
        Ok(n)
    }

    /// 依時間由舊到新排序（與 Go 版相同的 ORDER BY）；kind 為空表示全部。
    pub fn pulls(&self, acc: i64, kind: &str) -> DbResult<Vec<Record>> {
        let mut q = String::from(
            "SELECT r.category, r.native_type, r.pool_id, r.pool_name, r.record_id, r.item_id, r.item_name, r.rank_raw, r.tier,
			r.is_free, r.is_new, r.is_gift, r.time_raw, r.time_ms, a.game, r.item_type, r.source
			FROM records r JOIN accounts a ON a.id=r.account_id WHERE r.account_id=?",
        );
        match kind {
            "weapon" => q.push_str(" AND r.category='weapon'"),
            "" => {}
            _ => q.push_str(" AND r.category<>'weapon'"),
        }
        q.push_str(" ORDER BY (r.category='weapon'), length(r.record_id), r.record_id");
        let c = self.conn();
        let mut st = c.prepare(&q).map_err(sql_err)?;
        let rows = st
            .query_map([acc], |row| {
                let category: String = row.get(0)?;
                let game: String = row.get(14)?;
                let pool_type: String = row.get(1)?;
                let mut pool_name: String = row.get(3)?;
                let mut item_id: String = row.get(5)?;
                let mut item_name: String = row.get(6)?;
                let mut orig_name = String::new();
                if game == GAME_SILVER {
                    if pool_name.is_empty() {
                        pool_name = pool_type_name(&game, &pool_type);
                    }
                    // 官方紀錄沒有物品 ID、名稱跟著讀取語系走：一律換成穩定識別與繁中名，已存的英文紀錄不用重讀
                    if let Some((id, zh)) = crate::silver_names::resolve(&item_name) {
                        item_id = id.into();
                        if item_name != zh {
                            orig_name = std::mem::replace(&mut item_name, zh.into());
                        }
                    }
                }
                Ok(Record {
                    kind: kind_of(&category).into(),
                    category,
                    pool_type,
                    pool_id: row.get(2)?,
                    pool_name,
                    seq_id: row.get(4)?,
                    item_id,
                    item_name,
                    orig_name,
                    rarity: row.get(7)?,
                    tier: row.get(8)?,
                    is_free: row.get::<_, i64>(9)? == 1,
                    is_new: row.get::<_, i64>(10)? == 1,
                    gift: row.get::<_, i64>(11)? == 1,
                    gacha_ts: row.get(12)?,
                    time_ms: row.get(13)?,
                    game,
                    item_type: row.get(15)?,
                    raw: String::new(),
                    source: row.get(16)?,
                    kind_inferred: false,
                })
            })
            .map_err(sql_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
    }

    /// 匯入舊版 Tauri 程式的資料庫（pulls 表，以複本唯讀讀取），對應到指定的終末地帳號。
    pub fn import_tauri_legacy(&self, acc: i64, path: &Path) -> DbResult<i64> {
        let a = self.account(acc)?;
        if !a.game.is_empty() && a.game != GAME_ENDFIELD {
            return Err("舊版 Tauri 資料只能匯入終末地帳號".into());
        }
        let copy = crate::migrate::ReadOnlyCopy::new(path)?;
        let src = copy.open()?;
        let mut st = src.prepare("SELECT pool_type, seq_id, raw_json FROM pulls").map_err(|e| format!("讀取舊資料庫失敗：{e}"))?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
            .map_err(|e| format!("讀取舊資料庫失敗：{e}"))?;
        let mut recs = vec![];
        for row in rows {
            let (mut pt, seq, raw) = row.map_err(sql_err)?;
            pt = match pt.as_str() {
                "character_special" => "E_CharacterGachaPoolType_Special".into(),
                "character_standard" => "E_CharacterGachaPoolType_Standard".into(),
                "character_beginner" => "E_CharacterGachaPoolType_Beginner".into(),
                _ => pt,
            };
            let mut r = crate::record::parse_endfield_record("char", &pt, &raw);
            if r.seq_id.is_empty() {
                r.seq_id = seq;
            }
            recs.push(r);
        }
        drop(st);
        drop(src);
        self.insert_endfield_records(acc, &recs, "tauri-db")
    }

    /// 各遊戲概況（總覽頁用）。
    pub fn game_summary(&self) -> DbResult<Vec<(String, i64, i64)>> {
        let c = self.conn();
        let mut st = c
            .prepare("SELECT a.game, COUNT(DISTINCT a.id), COUNT(r.id) FROM accounts a LEFT JOIN records r ON r.account_id=a.id GROUP BY a.game")
            .map_err(sql_err)?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(sql_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
    }

    /// 各遊戲紀錄裡出現過的較高稀有度物品（物品 ID、名稱，去重）。只用來判斷本機圖鑑有沒有缺，不會送出去。
    pub fn notable_items(&self) -> DbResult<BTreeMap<String, Vec<(String, String)>>> {
        let c = self.conn();
        let mut st = c
            .prepare("SELECT DISTINCT a.game, r.item_id, r.item_name FROM records r JOIN accounts a ON a.id=r.account_id WHERE r.tier>=2 ORDER BY a.game, r.item_id, r.item_name")
            .map_err(sql_err)?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).map_err(sql_err)?;
        let mut out: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for row in rows {
            let (g, mut id, name) = row.map_err(sql_err)?;
            if g == GAME_SILVER {
                if let Some((sid, _)) = crate::silver_names::resolve(&name) {
                    id = sid.into();
                }
            }
            out.entry(g).or_default().push((id, name));
        }
        Ok(out)
    }

    pub fn record_count(&self) -> DbResult<i64> {
        self.conn().query_row("SELECT COUNT(*) FROM records", [], |r| r.get(0)).map_err(sql_err)
    }
}

/// 遊戲名稱（錯誤訊息用）。
/// 寫入用的物品 ID：白銀之城紀錄沒有 ID，以名稱對照表補上穩定識別（查不到就留空）。
fn stable_item_id<'a>(game: &str, r: &'a ImportRow) -> &'a str {
    if game == GAME_SILVER && r.item_id.is_empty() {
        if let Some((id, _)) = crate::silver_names::resolve(&r.name) {
            return id;
        }
    }
    &r.item_id
}

pub fn game_name(id: &str) -> String {
    games::game_of(id).map(|g| g.short.to_string()).unwrap_or_else(|| id.to_string())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn temp_store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("t.db")).unwrap();
        (dir, s)
    }

    #[test]
    fn import_dedup_and_conflict() {
        let (_d, s) = temp_store();
        let row = |id: &str, name: &str| ImportRow { game: GAME_SILVER.into(), uid: "u1".into(), native_type: "standard".into(), record_id: id.into(), name: name.into(), rank: 3, count: 1, ..Default::default() };
        let mut res = ImportResult::default();
        s.import_rows(&[row("1", "甲"), row("2", "乙")], "t", &mut res).unwrap();
        assert_eq!(res.added[GAME_SILVER], 2);
        let mut res = ImportResult::default();
        s.import_rows(&[row("1", "甲"), row("2", "乙")], "t", &mut res).unwrap();
        assert!(res.added.is_empty());
        let mut res = ImportResult::default();
        let e = s.import_rows(&[row("3", "丙"), row("2", "不同")], "t", &mut res).unwrap_err();
        assert!(e.contains("衝突"));
        assert_eq!(s.record_count().unwrap(), 2, "衝突時整批不寫");
        let accs = s.accounts().unwrap();
        assert_eq!(accs.len(), 1);
        assert_eq!(accs[0].pull_count, 2);
        let p = s.pulls(accs[0].id, "").unwrap();
        assert_eq!(p[0].pool_name, "固定劇目");
    }

    #[test]
    fn silver_english_names_show_chinese_and_dedup_across_languages() {
        let (_d, s) = temp_store();
        let row = |id: &str, name: &str, rank: i32| ImportRow { game: GAME_SILVER.into(), uid: "u1".into(), native_type: "limited".into(), record_id: id.into(), name: name.into(), rank, count: 1, time_raw: format!("2026-12-2{id} 10:00:00"), ..Default::default() };
        let mut res = ImportResult::default();
        // 一鍵讀取拿到的英文名稱（官方紀錄沒有物品 ID）
        s.import_rows(&[row("1", "Gratia", 5), row("2", "The Burning Stone Mystery", 5), row("3", "The Unknown Mystery", 3)], "t", &mut res).unwrap();
        assert_eq!(res.added[GAME_SILVER], 3);
        let acc = s.accounts().unwrap()[0].id;
        let p = s.pulls(acc, "").unwrap();
        let shown: Vec<(&str, &str, &str)> = p.iter().map(|r| (r.item_id.as_str(), r.item_name.as_str(), r.orig_name.as_str())).collect();
        assert_eq!(shown, vec![("role9", "庫拉蒂", "Gratia"), ("motive-burning-stone", "石中流火之謎", "The Burning Stone Mystery"), ("", "The Unknown Mystery", "")]);
        // 之後改用繁中重新讀到同一批：不重複、不算衝突
        let mut res = ImportResult::default();
        s.import_rows(&[row("1", "庫拉蒂・騎士", 5), row("2", "石中流火之謎", 5), row("3", "The Unknown Mystery", 3)], "t", &mut res).unwrap();
        assert!(res.added.is_empty());
        assert_eq!(s.record_count().unwrap(), 3);
        // 同一序號換成別的物品仍然擋下
        let mut res = ImportResult::default();
        let e = s.import_rows(&[row("1", "Tinsley", 5)], "t", &mut res).unwrap_err();
        assert!(e.contains("衝突"));
        // 新寫入的紀錄直接存穩定識別
        let ids: Vec<String> = s.conn().prepare("SELECT item_id FROM records ORDER BY record_id").unwrap().query_map([], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect();
        assert_eq!(ids, vec!["role9", "motive-burning-stone", ""]);
        // 圖鑑缺項判斷也用穩定識別
        let items = &s.notable_items().unwrap()[GAME_SILVER];
        assert!(items.contains(&("role9".to_string(), "Gratia".to_string())));
    }

    #[test]
    fn silver_old_records_still_open_and_rate() {
        // 0.5.0 以前匯入的紀錄（來源各種都有）照常讀得出來，評價改用觀察期間、起點不明就丟掉第一段。
        let (_d, s) = temp_store();
        let rows = |uid: &str, n: usize| -> Vec<ImportRow> {
            (1..=n)
                .map(|i| ImportRow {
                    game: GAME_SILVER.into(),
                    uid: uid.into(),
                    native_type: "limited".into(),
                    record_id: i.to_string(),
                    name: if i % 60 == 0 { "Gratia".into() } else { "x".into() },
                    rank: if i % 60 == 0 { 5 } else { 3 },
                    item_type: if i % 60 == 0 { "f".into() } else { String::new() },
                    time_raw: format!("2026-12-{:02} 10:{:02}:00", 15 + i / 60, i % 60),
                    time_ms: 1_797_328_800_000 + i as i64 * 60_000,
                    count: 1,
                    ..Default::default()
                })
                .collect()
        };
        let mut res = ImportResult::default();
        s.import_rows(&rows("old", 250), "silver-import", &mut res).unwrap();
        s.import_rows(&rows("new", 250), "silver-direct", &mut res).unwrap();
        let now = 1_798_761_600_000; // 2027-01-01
        for a in s.accounts().unwrap() {
            let recs = s.pulls(a.id, "").unwrap();
            assert_eq!(recs.len(), 250);
            let official = a.uid == "new";
            assert!(recs.iter().all(|r| r.source == if official { "silver-direct" } else { "silver-import" }));
            let st = crate::stats::full_stats_at(&recs, now);
            let r = st.iter().find(|p| p.pool_type == "limited").unwrap().rating.clone().unwrap();
            assert_eq!(r.method, "window");
            assert_eq!(r.start_known, official, "{}", a.uid);
            // 官方：250 抽全算（4 次、墊 10）；舊來源：第一個限定之後 190 抽（3 次、墊 10）
            assert_eq!((r.pulls, r.hits), if official { (250, 4) } else { (190, 3) });
            assert!(!r.insufficient && r.grade.is_some());
        }
    }

    #[test]
    fn silver_unlabeled_five_stars_in_old_records_are_judged_at_compute_time() {
        // 資料庫裡的舊紀錄沒標示（item_type 空字串），計算時依官方規則判斷；資料庫不改寫。
        let (_d, s) = temp_store();
        let five = |i: usize| -> Option<(&'static str, &'static str)> {
            match i {
                60 => Some(("Cinderella", "f")),
                100 => Some(("Rex", "")),          // 英文名、常駐 → 非限定
                130 => Some(("庫拉蒂・騎士", "")), // 中文名、常駐 → 非限定
                180 => Some(("Cinderella", "")),   // 第一期的當期限定 → 限定
                220 => Some(("Red Rose", "")),     // 同池已證實有標示 → 官方來源才算非限定
                _ => None,
            }
        };
        let rows = |uid: &str| -> Vec<ImportRow> {
            (1..=260)
                .map(|i| ImportRow {
                    game: GAME_SILVER.into(),
                    uid: uid.into(),
                    native_type: "limited".into(),
                    record_id: i.to_string(),
                    name: five(i).map(|f| f.0).unwrap_or("x").into(),
                    rank: if five(i).is_some() { 5 } else { 3 },
                    item_type: five(i).map(|f| f.1).unwrap_or("").into(),
                    time_raw: format!("2026-12-{:02} 10:{:02}:00", 15 + i / 60, i % 60),
                    time_ms: 1_797_328_800_000 + i as i64 * 60_000,
                    count: 1,
                    ..Default::default()
                })
                .collect()
        };
        let mut res = ImportResult::default();
        s.import_rows(&rows("csv"), "silver-manual", &mut res).unwrap();
        s.import_rows(&rows("new"), "silver-direct", &mut res).unwrap();
        let now = 1_798_761_600_000; // 2027-01-01
        for a in s.accounts().unwrap() {
            let recs = s.pulls(a.id, "").unwrap();
            assert_eq!(recs.iter().filter(|r| r.tier == 3 && r.item_type.is_empty()).count(), 4, "資料庫不改寫");
            let official = a.uid == "new";
            let st = crate::stats::full_stats_at(&recs, now);
            let p = st.iter().find(|p| p.pool_type == "limited").unwrap();
            let r = p.rating.clone().unwrap();
            let w = r.win.clone().unwrap();
            if official {
                // 歪不切段：260 抽全算，限定 2 次（墊 80），非限定 3 次
                assert_eq!((r.pulls, r.hits, r.intervals.clone()), (260, 2, vec![60, 120]));
                assert_eq!((w.wins, w.trials), (2, 5));
                assert_eq!(p.since_featured, Some(80));
                assert!(w.comment.contains("其中 4 次") && !w.comment.contains("無法判斷"), "{}", w.comment);
                assert!(r.window_note.contains("依官方規則判斷") && !r.window_note.contains("分段"), "{}", r.window_note);
            } else {
                // CSV：紅薔薇沒有依據，照舊當不明並切段；起點不明，從第一個限定之後算到紅薔薇前一抽
                assert_eq!((r.pulls, r.hits), (120 + 39, 1));
                assert_eq!((w.wins, w.trials), (2, 4));
                assert_eq!(p.since_featured, None);
                assert!(w.comment.contains("其中 3 次") && w.comment.contains("另有 1 個五星無法判斷"), "{}", w.comment);
            }
        }
    }

    #[test]
    fn endfield_upsert_keeps_token() {
        let (_d, s) = temp_store();
        let a = Account { provider: "gryphline".into(), uid: "1".into(), role_id: "r1".into(), nickname: "n".into(), server_id: "2".into(), ..Default::default() };
        let id = s.upsert_endfield_account(&a, "tok").unwrap();
        let id2 = s.upsert_endfield_account(&Account { nickname: String::new(), ..a.clone() }, "").unwrap();
        assert_eq!(id, id2);
        let acc = s.account(id).unwrap();
        assert!(acc.has_token);
        assert_eq!(acc.nickname, "n");
        assert_eq!(s.account_token(&acc).unwrap(), "tok");
        s.clear_token(id).unwrap();
        assert!(!s.account(id).unwrap().has_token);
        s.set_account_extra(id, "dataFolder", "X:\\a").unwrap();
        assert_eq!(s.account_extra(id, "dataFolder").unwrap(), "X:\\a");
    }
}
