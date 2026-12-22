"""
資料庫 Schema 定義。
使用 SQLite，透過純 SQL 管理，不引入 ORM 以降低依賴。
"""

CREATE_ACCOUNTS_TABLE = """
CREATE TABLE IF NOT EXISTS accounts (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    account_name TEXT    NOT NULL,
    uid          TEXT    NOT NULL DEFAULT '',
    role_id      TEXT    NOT NULL DEFAULT '',
    server_id    TEXT    NOT NULL DEFAULT '',
    token_hint   TEXT    NOT NULL DEFAULT '',
    created_at   TEXT    NOT NULL,
    updated_at   TEXT    NOT NULL,
    UNIQUE(uid, role_id)
)
"""

CREATE_PULLS_TABLE = """
CREATE TABLE IF NOT EXISTS pulls (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    uid        TEXT    NOT NULL,
    role_id    TEXT    NOT NULL DEFAULT '',
    server_id  TEXT    NOT NULL DEFAULT '',
    pool_type  TEXT    NOT NULL,
    seq_id     TEXT    NOT NULL DEFAULT '',
    record_id  TEXT    NOT NULL,
    item_id    TEXT    NOT NULL DEFAULT '',
    item_name  TEXT    NOT NULL DEFAULT '',
    rarity     INTEGER NOT NULL DEFAULT 0,
    is_up      INTEGER NOT NULL DEFAULT 0,
    draw_time  TEXT    NOT NULL DEFAULT '',
    raw_json   TEXT    NOT NULL DEFAULT '',
    UNIQUE(uid, role_id, record_id)
)
"""

CREATE_INDEXES = [
    "CREATE INDEX IF NOT EXISTS idx_pulls_uid_role_pool_time ON pulls(uid, role_id, pool_type, draw_time)",
    "CREATE INDEX IF NOT EXISTS idx_pulls_uid_role_seqid     ON pulls(uid, role_id, seq_id)",
    "CREATE INDEX IF NOT EXISTS idx_pulls_rarity              ON pulls(rarity)",
]

ALL_DDL = [CREATE_ACCOUNTS_TABLE, CREATE_PULLS_TABLE] + CREATE_INDEXES
