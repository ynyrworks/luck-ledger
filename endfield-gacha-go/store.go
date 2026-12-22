package main

import (
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"

	_ "modernc.org/sqlite"
)

type Store struct{ db *sql.DB }

// schemaVersion 為目前的資料庫版本（PRAGMA user_version）。
const schemaVersion = 2

// schemaV2 為通用資料表：多款遊戲共用 accounts / records。
// extra_json 預留給以後遊戲的擴充欄位。
const schemaV2 = `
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
`

// gameEndfield 為終末地在 accounts.game 的值。
const gameEndfield = "endfield"

// categoryByNative 把終末地角色池類型對應到通用 category。
var categoryByNative = map[string]string{
	"E_CharacterGachaPoolType_Special":  "special",
	"E_CharacterGachaPoolType_Rerun":    "rerun",
	"E_CharacterGachaPoolType_Joint":    "joint",
	"E_CharacterGachaPoolType_Standard": "standard",
	"E_CharacterGachaPoolType_Beginner": "beginner",
}

// categoryOf 由 kind 與原生類型推出 category；不認得的類型保留原字串。
func categoryOf(kind, nativeType string) string {
	if kind == "weapon" || strings.HasPrefix(nativeType, "weapon_") {
		return "weapon"
	}
	if c, ok := categoryByNative[nativeType]; ok {
		return c
	}
	return nativeType
}

// kindOf 由 category 推回 Record.Kind。
func kindOf(category string) string {
	if category == "weapon" {
		return "weapon"
	}
	return "char"
}

// tierOf 把終末地星級換成通用 tier（3 金、2 紫、1 藍）。
func tierOf(rarity int) int {
	switch rarity {
	case 6:
		return 3
	case 5:
		return 2
	case 4:
		return 1
	}
	return 0
}

// parseTimeMs 將原始時間字串轉成毫秒；空值或無法解析回傳 0。
func parseTimeMs(raw string) int64 {
	raw = strings.TrimSpace(raw)
	if raw == "" {
		return 0
	}
	n, err := strconv.ParseInt(raw, 10, 64)
	if err != nil || n < 0 {
		return 0
	}
	if n < 100_000_000_000 { // 看起來是秒
		n *= 1000
	}
	return n
}

// migrateHook 供測試在遷移交易中注入失敗；正式程式為 nil。
var migrateHook func(stage string) error

func hasTable(db *sql.DB, name string) (bool, error) {
	var n int
	err := db.QueryRow(`SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?`, name).Scan(&n)
	return n > 0, err
}

func openStore(path string) (*Store, error) {
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return nil, err
	}
	dsn := "file:" + filepath.ToSlash(path) +
		"?_pragma=foreign_keys(1)&_pragma=journal_mode(WAL)&_pragma=busy_timeout(5000)"
	db, err := sql.Open("sqlite", dsn)
	if err != nil {
		return nil, err
	}
	db.SetMaxOpenConns(1)
	fail := func(err error) (*Store, error) {
		db.Close()
		return nil, err
	}
	var ver int
	if err := db.QueryRow(`PRAGMA user_version`).Scan(&ver); err != nil {
		return fail(err)
	}
	oldPulls, err := hasTable(db, "pulls")
	if err != nil {
		return fail(err)
	}
	if ver < schemaVersion && oldPulls {
		if err := migrateV2(db, path); err != nil {
			return fail(fmt.Errorf("資料庫遷移失敗（原資料未變動）：%w", err))
		}
	} else if ver < schemaVersion {
		// 全新資料庫：直接建 v2，不備份。
		tx, err := db.Begin()
		if err != nil {
			return fail(err)
		}
		if _, err := tx.Exec(schemaV2); err != nil {
			tx.Rollback()
			return fail(err)
		}
		if _, err := tx.Exec(fmt.Sprintf(`PRAGMA user_version=%d`, schemaVersion)); err != nil {
			tx.Rollback()
			return fail(err)
		}
		if err := tx.Commit(); err != nil {
			return fail(err)
		}
	}
	return &Store{db}, nil
}

// backupDB 以 VACUUM INTO 備份（會包含 -wal 內的資料），並核對 pulls 筆數。
func backupDB(db *sql.DB, path string, want int) (string, error) {
	dir := filepath.Join(filepath.Dir(path), "backup")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return "", err
	}
	dst := filepath.Join(dir, fmt.Sprintf("%s-pre-v2-%s.db", filepath.Base(path), time.Now().Format("20060102-150405")))
	if _, err := os.Stat(dst); err == nil {
		return "", fmt.Errorf("備份檔已存在：%s", dst)
	}
	if _, err := db.Exec(`VACUUM INTO '` + strings.ReplaceAll(filepath.ToSlash(dst), "'", "''") + `'`); err != nil {
		return "", fmt.Errorf("備份失敗：%w", err)
	}
	bk, err := sql.Open("sqlite", "file:"+filepath.ToSlash(dst)+"?mode=ro")
	if err != nil {
		return "", err
	}
	defer bk.Close()
	var got int
	if err := bk.QueryRow(`SELECT COUNT(*) FROM pulls`).Scan(&got); err != nil {
		return "", fmt.Errorf("備份核對失敗：%w", err)
	}
	if got != want {
		return "", fmt.Errorf("備份筆數不符：原 %d、備份 %d", want, got)
	}
	return dst, nil
}

// migrateV2 把舊 accounts / pulls 搬到通用 accounts / records。
// 先備份並核對，再於單一交易內完成；任何錯誤都 rollback。
func migrateV2(db *sql.DB, path string) error {
	var oldCount, oldAcc int
	if err := db.QueryRow(`SELECT COUNT(*) FROM pulls`).Scan(&oldCount); err != nil {
		return err
	}
	if err := db.QueryRow(`SELECT COUNT(*) FROM accounts`).Scan(&oldAcc); err != nil {
		return err
	}
	if _, err := backupDB(db, path, oldCount); err != nil {
		return err
	}
	hook := func(stage string) error {
		if migrateHook != nil {
			return migrateHook(stage)
		}
		return nil
	}
	tx, err := db.Begin()
	if err != nil {
		return err
	}
	defer tx.Rollback()
	if _, err := tx.Exec(`ALTER TABLE accounts RENAME TO accounts_old`); err != nil {
		return err
	}
	if _, err := tx.Exec(schemaV2); err != nil {
		return err
	}
	if _, err := tx.Exec(`INSERT INTO accounts(id, game, server, uid, role_id, nickname, server_id, server_name,
			credential_enc, last_sync, created_at, extra_json)
		SELECT id, ?, provider, uid, role_id, nickname, server_id, server_name, token_enc, last_sync, created_at, ''
		FROM accounts_old`, gameEndfield); err != nil {
		return err
	}
	type row struct {
		id, acc                               int64
		kind, pt, pid, pname, seq, iid, iname string
		rarity, free, nw, gift                int
		ts, raw                               string
	}
	rows, err := tx.Query(`SELECT id, account_id, kind, pool_type, pool_id, pool_name, seq_id, item_id, item_name,
		rarity, is_free, is_new, gift, gacha_ts, raw_json FROM pulls ORDER BY id`)
	if err != nil {
		return err
	}
	var all []row
	for rows.Next() {
		var r row
		if err := rows.Scan(&r.id, &r.acc, &r.kind, &r.pt, &r.pid, &r.pname, &r.seq, &r.iid, &r.iname,
			&r.rarity, &r.free, &r.nw, &r.gift, &r.ts, &r.raw); err != nil {
			rows.Close()
			return err
		}
		all = append(all, r)
	}
	if err := rows.Err(); err != nil {
		rows.Close()
		return err
	}
	rows.Close()
	st, err := tx.Prepare(`INSERT INTO records(id, account_id, category, native_type, pool_id, pool_name, record_id,
		item_id, item_name, rank_raw, tier, count, is_free, is_new, is_gift, time_ms, time_raw, source, raw_json)
		VALUES(?,?,?,?,?,?,?,?,?,?,?,1,?,?,?,?,?,'api',?)`)
	if err != nil {
		return err
	}
	defer st.Close()
	for _, r := range all {
		if _, err := st.Exec(r.id, r.acc, categoryOf(r.kind, r.pt), r.pt, r.pid, r.pname, r.seq, r.iid, r.iname,
			r.rarity, tierOf(r.rarity), r.free, r.nw, r.gift, parseTimeMs(r.ts), r.ts, r.raw); err != nil {
			return err
		}
	}
	if err := hook("copied"); err != nil {
		return err
	}
	var n, na int
	if err := tx.QueryRow(`SELECT COUNT(*) FROM records`).Scan(&n); err != nil {
		return err
	}
	if err := tx.QueryRow(`SELECT COUNT(*) FROM accounts`).Scan(&na); err != nil {
		return err
	}
	if n != oldCount || na != oldAcc {
		return fmt.Errorf("遷移後筆數不符：紀錄 %d/%d、帳號 %d/%d", n, oldCount, na, oldAcc)
	}
	if _, err := tx.Exec(`DROP TABLE pulls`); err != nil {
		return err
	}
	if _, err := tx.Exec(`DROP TABLE accounts_old`); err != nil {
		return err
	}
	if _, err := tx.Exec(fmt.Sprintf(`PRAGMA user_version=%d`, schemaVersion)); err != nil {
		return err
	}
	return tx.Commit()
}

type Account struct {
	ID         int64  `json:"id"`
	Game       string `json:"game"`
	Provider   string `json:"provider"`
	UID        string `json:"uid"`
	RoleID     string `json:"roleId"`
	Nickname   string `json:"nickname"`
	ServerID   string `json:"serverId"`
	ServerName string `json:"serverName"`
	HasToken   bool   `json:"hasToken"`
	LastSync   string `json:"lastSync"`
	PullCount  int    `json:"pullCount"`
	tokenEnc   []byte
}

func now() string { return time.Now().Format("2006-01-02 15:04:05") }

// upsertAccount 依 (game, server, role_id) 新增或更新；accountToken 為空則保留舊值。
// Provider 存在 accounts.server。
func (s *Store) upsertAccount(a Account, accountToken string) (int64, error) {
	var enc []byte
	if accountToken != "" {
		var err error
		if enc, err = protect([]byte(accountToken)); err != nil {
			return 0, fmt.Errorf("加密 token 失敗：%w", err)
		}
	}
	var id int64
	err := s.db.QueryRow(`SELECT id FROM accounts WHERE game=? AND server=? AND role_id=?`,
		gameEndfield, a.Provider, a.RoleID).Scan(&id)
	if errors.Is(err, sql.ErrNoRows) {
		res, err := s.db.Exec(`
			INSERT INTO accounts(game, server, uid, role_id, nickname, server_id, server_name, credential_enc, created_at)
			VALUES(?,?,?,?,?,?,?,?,?)`,
			gameEndfield, a.Provider, a.UID, a.RoleID, a.Nickname, a.ServerID, a.ServerName, enc, now())
		if err != nil {
			return 0, err
		}
		return res.LastInsertId()
	}
	if err != nil {
		return 0, err
	}
	_, err = s.db.Exec(`
		UPDATE accounts SET
			uid = CASE WHEN ? <> '' THEN ? ELSE uid END,
			nickname = CASE WHEN ? <> '' THEN ? ELSE nickname END,
			server_id = CASE WHEN ? <> '' THEN ? ELSE server_id END,
			server_name = CASE WHEN ? <> '' THEN ? ELSE server_name END,
			credential_enc = COALESCE(?, credential_enc)
		WHERE id=?`,
		a.UID, a.UID, a.Nickname, a.Nickname, a.ServerID, a.ServerID, a.ServerName, a.ServerName, enc, id)
	return id, err
}

const accountCols = `a.id, a.game, a.server, a.uid, a.role_id, a.nickname, a.server_id, a.server_name, a.credential_enc, a.last_sync,
	(SELECT COUNT(*) FROM records p WHERE p.account_id = a.id)`

func scanAccount(sc interface{ Scan(...any) error }) (Account, error) {
	var a Account
	err := sc.Scan(&a.ID, &a.Game, &a.Provider, &a.UID, &a.RoleID, &a.Nickname, &a.ServerID, &a.ServerName, &a.tokenEnc, &a.LastSync, &a.PullCount)
	a.HasToken = len(a.tokenEnc) > 0
	return a, err
}

func (s *Store) accounts() ([]Account, error) {
	rows, err := s.db.Query(`SELECT ` + accountCols + ` FROM accounts a ORDER BY a.id`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := []Account{}
	for rows.Next() {
		a, err := scanAccount(rows)
		if err != nil {
			return nil, err
		}
		out = append(out, a)
	}
	return out, rows.Err()
}

func (s *Store) account(id int64) (Account, error) {
	a, err := scanAccount(s.db.QueryRow(`SELECT `+accountCols+` FROM accounts a WHERE a.id=?`, id))
	if errors.Is(err, sql.ErrNoRows) {
		return a, errors.New("找不到帳號")
	}
	return a, err
}

func (s *Store) accountToken(a Account) (string, error) {
	b, err := unprotect(a.tokenEnc)
	return string(b), err
}

func (s *Store) clearToken(id int64) error {
	_, err := s.db.Exec(`UPDATE accounts SET credential_enc = NULL WHERE id=?`, id)
	return err
}

func (s *Store) deleteAccount(id int64) error {
	_, err := s.db.Exec(`DELETE FROM accounts WHERE id=?`, id)
	return err
}

// accountExtra 讀取帳號 extra_json（JSON 物件）內的字串欄位；沒有或格式不符回傳空字串。
func (s *Store) accountExtra(id int64, key string) (string, error) {
	var raw string
	if err := s.db.QueryRow(`SELECT extra_json FROM accounts WHERE id=?`, id).Scan(&raw); err != nil {
		return "", err
	}
	if raw == "" {
		return "", nil
	}
	var m map[string]any
	if json.Unmarshal([]byte(raw), &m) != nil {
		return "", nil
	}
	v, _ := m[key].(string)
	return v, nil
}

// setAccountExtra 寫入 extra_json 的單一字串欄位，保留其他欄位。
func (s *Store) setAccountExtra(id int64, key, val string) error {
	var raw string
	if err := s.db.QueryRow(`SELECT extra_json FROM accounts WHERE id=?`, id).Scan(&raw); err != nil {
		return err
	}
	m := map[string]any{}
	if raw != "" {
		if json.Unmarshal([]byte(raw), &m) != nil || m == nil {
			m = map[string]any{}
		}
	}
	m[key] = val
	b, err := json.Marshal(m)
	if err != nil {
		return err
	}
	_, err = s.db.Exec(`UPDATE accounts SET extra_json=? WHERE id=?`, string(b), id)
	return err
}

func (s *Store) touchSync(id int64) error {
	_, err := s.db.Exec(`UPDATE accounts SET last_sync=? WHERE id=?`, now(), id)
	return err
}

// knownSeqs 回傳該帳號、該原生類型已有的 record_id（kind 已由類型決定，保留參數供呼叫端相容）。
func (s *Store) knownSeqs(accID int64, kind, poolType string) (map[string]bool, error) {
	rows, err := s.db.Query(`SELECT record_id FROM records WHERE account_id=? AND native_type=?`, accID, poolType)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	m := map[string]bool{}
	for rows.Next() {
		var s string
		if err := rows.Scan(&s); err != nil {
			return nil, err
		}
		m[s] = true
	}
	return m, rows.Err()
}

// insertRecords 以 INSERT OR IGNORE 去重，回傳實際新增筆數；source 記錄資料來源。
func (s *Store) insertRecords(accID int64, recs []Record, source string) (int, error) {
	tx, err := s.db.Begin()
	if err != nil {
		return 0, err
	}
	defer tx.Rollback()
	st, err := tx.Prepare(`INSERT OR IGNORE INTO records
		(account_id, category, native_type, pool_id, pool_name, record_id, item_id, item_name,
		 rank_raw, tier, count, is_free, is_new, is_gift, time_ms, time_raw, source, raw_json)
		VALUES(?,?,?,?,?,?,?,?,?,?,1,?,?,?,?,?,?,?)`)
	if err != nil {
		return 0, err
	}
	defer st.Close()
	n := 0
	for _, r := range recs {
		res, err := st.Exec(accID, categoryOf(r.Kind, r.PoolType), r.PoolType, r.PoolID, r.PoolName, r.SeqID,
			r.ItemID, r.ItemName, r.Rarity, tierOf(r.Rarity), b2i(r.IsFree), b2i(r.IsNew), b2i(r.Gift),
			parseTimeMs(r.GachaTs), r.GachaTs, source, r.Raw)
		if err != nil {
			return 0, err
		}
		if c, _ := res.RowsAffected(); c > 0 {
			n++
		}
	}
	return n, tx.Commit()
}

func b2i(b bool) int {
	if b {
		return 1
	}
	return 0
}

// pulls 依時間由舊到新排序（record_id 為數字字串）；kind 為空表示全部。
func (s *Store) pulls(accID int64, kind string) ([]Record, error) {
	q := `SELECT r.category, r.native_type, r.pool_id, r.pool_name, r.record_id, r.item_id, r.item_name, r.rank_raw, r.tier,
			r.is_free, r.is_new, r.is_gift, r.time_raw, r.time_ms, a.game, r.item_type
			FROM records r JOIN accounts a ON a.id=r.account_id WHERE r.account_id=?`
	args := []any{accID}
	switch kind {
	case "weapon":
		q += ` AND r.category='weapon'`
	case "":
	default:
		q += ` AND r.category<>'weapon'`
	}
	q += ` ORDER BY (r.category='weapon'), length(r.record_id), r.record_id`
	rows, err := s.db.Query(q, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Record
	for rows.Next() {
		var r Record
		var free, nw, gift int
		if err := rows.Scan(&r.Category, &r.PoolType, &r.PoolID, &r.PoolName, &r.SeqID, &r.ItemID, &r.ItemName,
			&r.Rarity, &r.Tier, &free, &nw, &gift, &r.GachaTs, &r.TimeMs, &r.Game, &r.ItemType); err != nil {
			return nil, err
		}
		r.Kind = kindOf(r.Category)
		if r.Game == gameSilver && r.PoolName == "" {
			r.PoolName = poolTypeName(r.Game, r.PoolType)
		}
		r.IsFree, r.IsNew, r.Gift = free == 1, nw == 1, gift == 1
		out = append(out, r)
	}
	return out, rows.Err()
}

// importLegacy 匯入舊版 Tauri 程式的資料庫（pulls 表），對應到指定帳號。
func (s *Store) importLegacy(accID int64, path string) (int, error) {
	if _, err := os.Stat(path); err != nil {
		return 0, fmt.Errorf("找不到舊資料庫：%s", path)
	}
	old, err := sql.Open("sqlite", "file:"+filepath.ToSlash(path)+"?mode=ro")
	if err != nil {
		return 0, err
	}
	defer old.Close()
	rows, err := old.Query(`SELECT pool_type, seq_id, raw_json FROM pulls`)
	if err != nil {
		return 0, fmt.Errorf("讀取舊資料庫失敗：%w", err)
	}
	defer rows.Close()
	legacyType := map[string]string{
		"character_special":  "E_CharacterGachaPoolType_Special",
		"character_standard": "E_CharacterGachaPoolType_Standard",
		"character_beginner": "E_CharacterGachaPoolType_Beginner",
	}
	var recs []Record
	for rows.Next() {
		var pt, seq, raw string
		if err := rows.Scan(&pt, &seq, &raw); err != nil {
			return 0, err
		}
		if t, ok := legacyType[pt]; ok {
			pt = t
		}
		r := parseRecord("char", pt, []byte(raw))
		if r.SeqID == "" {
			r.SeqID = seq
		}
		recs = append(recs, r)
	}
	if err := rows.Err(); err != nil {
		return 0, err
	}
	return s.insertRecords(accID, recs, "tauri-db")
}
