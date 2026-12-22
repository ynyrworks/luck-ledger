"""
Repository：本地 SQLite 存取層。
"""

import sqlite3
import os
from datetime import datetime, timezone
from typing import Optional
from src.db.models import ALL_DDL
from src.utils.logger import get_logger

logger = get_logger(__name__)

DB_PATH = os.path.join(os.path.dirname(__file__), '..', '..', 'data', 'endfield_gacha.db')


class Repository:
    def __init__(self, db_path: str = DB_PATH):
        os.makedirs(os.path.dirname(db_path), exist_ok=True)
        self.db_path = db_path
        self._init_db()

    def _connect(self) -> sqlite3.Connection:
        conn = sqlite3.connect(self.db_path)
        conn.row_factory = sqlite3.Row
        conn.execute('PRAGMA journal_mode=WAL')
        conn.execute('PRAGMA foreign_keys=ON')
        return conn

    def _init_db(self):
        with self._connect() as conn:
            for ddl in ALL_DDL:
                conn.execute(ddl)
        logger.debug('DB initialised at %s', self.db_path)

    # ── Accounts ───────────────────────────────────────────────────────────

    def upsert_account(self, account_name: str, uid: str, role_id: str,
                       server_id: str, token_hint: str) -> int:
        now = datetime.now(timezone.utc).isoformat()
        with self._connect() as conn:
            cur = conn.execute(
                """INSERT INTO accounts(account_name, uid, role_id, server_id, token_hint, created_at, updated_at)
                   VALUES(?,?,?,?,?,?,?)
                   ON CONFLICT(uid, role_id) DO UPDATE SET
                       account_name=excluded.account_name,
                       server_id=excluded.server_id,
                       token_hint=excluded.token_hint,
                       updated_at=excluded.updated_at""",
                (account_name, uid, role_id, server_id, token_hint, now, now),
            )
            return cur.lastrowid

    def list_accounts(self) -> list[dict]:
        with self._connect() as conn:
            rows = conn.execute('SELECT * FROM accounts ORDER BY updated_at DESC').fetchall()
            return [dict(r) for r in rows]

    def get_account(self, uid: str, role_id: str) -> Optional[dict]:
        with self._connect() as conn:
            row = conn.execute(
                'SELECT * FROM accounts WHERE uid=? AND role_id=?', (uid, role_id)
            ).fetchone()
            return dict(row) if row else None

    def delete_account(self, uid: str, role_id: str):
        with self._connect() as conn:
            conn.execute('DELETE FROM accounts WHERE uid=? AND role_id=?', (uid, role_id))
            conn.execute('DELETE FROM pulls WHERE uid=? AND role_id=?', (uid, role_id))

    # ── Pulls ──────────────────────────────────────────────────────────────

    def insert_pulls(self, records: list[dict]) -> int:
        """批次插入，重複紀錄自動忽略。回傳實際新增數量。"""
        inserted = 0
        with self._connect() as conn:
            for r in records:
                cur = conn.execute(
                    """INSERT OR IGNORE INTO pulls
                       (uid, role_id, server_id, pool_type, seq_id, record_id,
                        item_id, item_name, rarity, is_up, draw_time, raw_json)
                       VALUES(?,?,?,?,?,?,?,?,?,?,?,?)""",
                    (r['uid'], r['role_id'], r['server_id'], r['pool_type'],
                     r['seq_id'], r['record_id'], r['item_id'], r['item_name'],
                     r['rarity'], int(r['is_up']), r['draw_time'], r['raw_json']),
                )
                inserted += cur.rowcount
        logger.info('Inserted %d new records (total submitted: %d)', inserted, len(records))
        return inserted

    def get_pulls(self, uid: str, role_id: str, pool_type: str = None) -> list[dict]:
        sql = 'SELECT * FROM pulls WHERE uid=? AND role_id=?'
        params: list = [uid, role_id]
        if pool_type:
            sql += ' AND pool_type=?'
            params.append(pool_type)
        sql += ' ORDER BY draw_time ASC, seq_id ASC'
        with self._connect() as conn:
            rows = conn.execute(sql, params).fetchall()
            return [dict(r) for r in rows]

    def get_latest_end_id(self, uid: str, role_id: str, pool_type: str) -> Optional[str]:
        """取得該池最新一筆 record_id，作為增量同步的 end_id 遊標。"""
        with self._connect() as conn:
            row = conn.execute(
                'SELECT record_id FROM pulls WHERE uid=? AND role_id=? AND pool_type=? ORDER BY draw_time DESC, seq_id DESC LIMIT 1',
                (uid, role_id, pool_type),
            ).fetchone()
            return row['record_id'] if row else None

    def count_pulls(self, uid: str, role_id: str, pool_type: str = None) -> int:
        sql = 'SELECT COUNT(*) FROM pulls WHERE uid=? AND role_id=?'
        params: list = [uid, role_id]
        if pool_type:
            sql += ' AND pool_type=?'
            params.append(pool_type)
        with self._connect() as conn:
            return conn.execute(sql, params).fetchone()[0]
