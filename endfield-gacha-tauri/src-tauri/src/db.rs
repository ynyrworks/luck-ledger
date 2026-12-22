//! SQLite 本地儲存層（rusqlite）

use anyhow::Result;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

fn db_path() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    exe.parent().unwrap_or_else(|| std::path::Path::new("."))
        .join("data")
        .join("endfield_gacha.db")
}

pub struct Database(Mutex<Connection>);

impl Database {
    pub fn open() -> Result<Self> {
        let path = db_path();
        std::fs::create_dir_all(path.parent().unwrap())?;
        let conn = Connection::open(&path)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")?;
        Self::init(&conn)?;
        log::info!("DB opened: {}", path.display());
        Ok(Self(Mutex::new(conn)))
    }

    fn init(conn: &Connection) -> Result<()> {
        conn.execute_batch(r#"
            CREATE TABLE IF NOT EXISTS accounts (
                id           INTEGER PRIMARY KEY AUTOINCREMENT,
                account_name TEXT NOT NULL,
                uid          TEXT NOT NULL DEFAULT '',
                server_id    TEXT NOT NULL DEFAULT '',
                token_hint   TEXT NOT NULL DEFAULT '',
                created_at   TEXT NOT NULL,
                updated_at   TEXT NOT NULL,
                UNIQUE(uid)
            );
            CREATE TABLE IF NOT EXISTS pulls (
                id         INTEGER PRIMARY KEY AUTOINCREMENT,
                uid        TEXT NOT NULL DEFAULT '',
                server_id  TEXT NOT NULL DEFAULT '',
                pool_type  TEXT NOT NULL,
                seq_id     TEXT NOT NULL DEFAULT '',
                char_id    TEXT NOT NULL DEFAULT '',
                char_name  TEXT NOT NULL DEFAULT '',
                rarity     INTEGER NOT NULL DEFAULT 0,
                is_new     INTEGER NOT NULL DEFAULT 0,
                gacha_ts   TEXT NOT NULL DEFAULT '',
                pool_id    TEXT NOT NULL DEFAULT '',
                pool_name  TEXT NOT NULL DEFAULT '',
                raw_json   TEXT NOT NULL DEFAULT '',
                UNIQUE(uid, seq_id)
            );
            CREATE INDEX IF NOT EXISTS idx_pulls_uid_pool_ts
                ON pulls(uid, pool_type, gacha_ts);
        "#)?;
        Ok(())
    }

    // ── Accounts ────────────────────────────────────────────────────────────

    pub fn upsert_account(&self, name: &str, uid: &str, server_id: &str, token_hint: &str) -> Result<()> {
        let now = chrono::Utc::now().to_rfc3339();
        self.0.lock().unwrap().execute(
            r#"INSERT INTO accounts(account_name, uid, server_id, token_hint, created_at, updated_at)
               VALUES(?1,?2,?3,?4,?5,?5)
               ON CONFLICT(uid) DO UPDATE SET
                   account_name=excluded.account_name,
                   server_id=excluded.server_id,
                   token_hint=excluded.token_hint,
                   updated_at=excluded.updated_at"#,
            params![name, uid, server_id, token_hint, now],
        )?;
        Ok(())
    }

    pub fn list_accounts(&self) -> Result<Vec<Account>> {
        let conn = self.0.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, account_name, uid, server_id, token_hint, updated_at \
             FROM accounts ORDER BY updated_at DESC"
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Account {
                id:           r.get(0)?,
                account_name: r.get(1)?,
                uid:          r.get(2)?,
                server_id:    r.get(3)?,
                token_hint:   r.get(4)?,
                updated_at:   r.get(5)?,
            })
        })?;
        Ok(rows.flatten().collect())
    }

    pub fn delete_account(&self, uid: &str) -> Result<()> {
        let conn = self.0.lock().unwrap();
        conn.execute("DELETE FROM pulls WHERE uid=?1", params![uid])?;
        conn.execute("DELETE FROM accounts WHERE uid=?1", params![uid])?;
        Ok(())
    }

    // ── Pulls ────────────────────────────────────────────────────────────────

    pub fn insert_pulls(&self, records: &[Pull]) -> Result<usize> {
        let mut conn = self.0.lock().unwrap();
        let tx = conn.transaction()?;
        let mut inserted = 0usize;
        for r in records {
            let n = tx.execute(
                r#"INSERT OR IGNORE INTO pulls
                   (uid, server_id, pool_type, seq_id, char_id, char_name,
                    rarity, is_new, gacha_ts, pool_id, pool_name, raw_json)
                   VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)"#,
                params![
                    r.uid, r.server_id, r.pool_type, r.seq_id,
                    r.char_id, r.char_name, r.rarity, r.is_new as i32,
                    r.gacha_ts, r.pool_id, r.pool_name, r.raw_json,
                ],
            )?;
            inserted += n;
        }
        tx.commit()?;
        log::info!("Inserted {inserted}/{} records", records.len());
        Ok(inserted)
    }

    pub fn get_pulls(&self, uid: &str, pool_type: Option<&str>) -> Result<Vec<Pull>> {
        let conn = self.0.lock().unwrap();
        let (sql, params_vec): (String, Vec<String>) = if let Some(pt) = pool_type {
            (
                "SELECT uid,server_id,pool_type,seq_id,char_id,char_name,rarity,is_new,gacha_ts,pool_id,pool_name,raw_json \
                 FROM pulls WHERE uid=?1 AND pool_type=?2 ORDER BY gacha_ts ASC, seq_id ASC".into(),
                vec![uid.into(), pt.into()],
            )
        } else {
            (
                "SELECT uid,server_id,pool_type,seq_id,char_id,char_name,rarity,is_new,gacha_ts,pool_id,pool_name,raw_json \
                 FROM pulls WHERE uid=?1 ORDER BY gacha_ts ASC, seq_id ASC".into(),
                vec![uid.into()],
            )
        };
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(params_vec.iter()), |r| {
            Ok(Pull {
                uid:       r.get(0)?,
                server_id: r.get(1)?,
                pool_type: r.get(2)?,
                seq_id:    r.get(3)?,
                char_id:   r.get(4)?,
                char_name: r.get(5)?,
                rarity:    r.get(6)?,
                is_new:    r.get::<_, i32>(7)? != 0,
                gacha_ts:  r.get(8)?,
                pool_id:   r.get(9)?,
                pool_name: r.get(10)?,
                raw_json:  r.get(11)?,
            })
        })?;
        Ok(rows.flatten().collect())
    }

    /// 取最新一筆的 seq_id 作為增量同步遊標
    pub fn get_max_seq_id(&self, uid: &str, pool_type: &str) -> Result<Option<String>> {
        let conn = self.0.lock().unwrap();
        let result = conn.query_row(
            "SELECT seq_id FROM pulls WHERE uid=?1 AND pool_type=?2 \
             ORDER BY seq_id DESC LIMIT 1",
            params![uid, pool_type],
            |r| r.get(0),
        );
        match result {
            Ok(id) => Ok(Some(id)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}

// ── 資料結構 ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id:           i64,
    pub account_name: String,
    pub uid:          String,
    pub server_id:    String,
    pub token_hint:   String,
    pub updated_at:   String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pull {
    pub uid:       String,
    pub server_id: String,
    pub pool_type: String,
    pub seq_id:    String,
    pub char_id:   String,
    pub char_name: String,
    pub rarity:    u8,
    pub is_new:    bool,
    pub gacha_ts:  String,
    pub pool_id:   String,
    pub pool_name: String,
    pub raw_json:  String,
}
