package main

import (
	"database/sql"
	"encoding/json"
	"errors"
	"io"
	"os"
	"path/filepath"
	"testing"
)

const oldSchema = `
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
	raw_json TEXT NOT NULL DEFAULT '', UNIQUE(account_id, kind, pool_type, seq_id));
`

// 建立舊 schema 暫存庫，回傳路徑與筆數。
func makeOldDB(t *testing.T) (string, int) {
	t.Helper()
	path := filepath.Join(testDir(t), "old.db")
	db, err := sql.Open("sqlite", "file:"+filepath.ToSlash(path)+"?_pragma=journal_mode(WAL)")
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	if _, err := db.Exec(oldSchema); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Exec(`INSERT INTO accounts(provider, uid, role_id, nickname, server_id, server_name, token_enc, last_sync, created_at)
		VALUES('gryphline','u1','r1','nick','2','srv',x'0102','2026-01-01 00:00:00','2026-01-01 00:00:00')`); err != nil {
		t.Fatal(err)
	}
	ins := `INSERT INTO pulls(account_id, kind, pool_type, pool_id, pool_name, seq_id, item_id, item_name, rarity, is_free, is_new, gift, gacha_ts, raw_json)
		VALUES(1,?,?,?,?,?,?,?,?,?,?,?,?,?)`
	rows := [][]any{
		{"char", "E_CharacterGachaPoolType_Special", "p1", "池", "10", "c1", "甲", 6, 0, 1, 0, "1780732100228", "{}"},
		{"char", "E_CharacterGachaPoolType_Rerun", "p2", "池", "11", "c2", "乙", 5, 1, 0, 0, "", "{}"},
		{"char", "E_CharacterGachaPoolType_Joint", "p3", "池", "12", "c3", "丙", 4, 0, 0, 1, "abc", "{}"},
		{"char", "E_CharacterGachaPoolType_Standard", "p4", "池", "13", "c4", "丁", 3, 0, 0, 0, "1780732100229", "{}"},
		{"char", "E_CharacterGachaPoolType_Beginner", "p5", "池", "14", "c5", "戊", 6, 0, 0, 0, "1780732100230", "{}"},
		{"char", "E_Future_Type", "p6", "池", "15", "c6", "己", 6, 0, 0, 0, "1780732100231", "{}"},
		{"weapon", "weapon_special", "w1", "池", "9", "w1", "武", 6, 0, 0, 0, "1780732100232", "{}"},
		{"weapon", "weapon_constant", "w2", "池", "100", "w2", "武2", 5, 0, 0, 0, "1780732100233", "{}"},
	}
	for _, r := range rows {
		if _, err := db.Exec(ins, r...); err != nil {
			t.Fatal(err)
		}
	}
	return path, len(rows)
}

func backups(t *testing.T, dbPath string) []string {
	t.Helper()
	m, _ := filepath.Glob(filepath.Join(filepath.Dir(dbPath), "backup", "*-pre-v2-*.db"))
	return m
}

func count(t *testing.T, db *sql.DB, table string) int {
	t.Helper()
	var n int
	if err := db.QueryRow(`SELECT COUNT(*) FROM ` + table).Scan(&n); err != nil {
		t.Fatal(err)
	}
	return n
}

func TestMigrateV2(t *testing.T) {
	path, want := makeOldDB(t)
	st, err := openStore(path)
	if err != nil {
		t.Fatal(err)
	}
	if got := count(t, st.db, "records"); got != want {
		t.Fatalf("records = %d, want %d", got, want)
	}
	if ok, _ := hasTable(st.db, "pulls"); ok {
		t.Fatal("舊 pulls 表應已刪除")
	}
	var ver int
	st.db.QueryRow(`PRAGMA user_version`).Scan(&ver)
	if ver != 2 {
		t.Fatalf("user_version = %d", ver)
	}
	var game, server, uid string
	var cred []byte
	if err := st.db.QueryRow(`SELECT game, server, uid, credential_enc FROM accounts WHERE id=1`).Scan(&game, &server, &uid, &cred); err != nil {
		t.Fatal(err)
	}
	if game != "endfield" || server != "gryphline" || uid != "u1" || len(cred) != 2 {
		t.Fatalf("帳號對應錯誤：%s %s %s %v", game, server, uid, cred)
	}
	type rec struct {
		cat, native, recID, src, raw    string
		rank, tier, cnt, free, nw, gift int
		ms                              int64
	}
	get := func(seq string) rec {
		var r rec
		err := st.db.QueryRow(`SELECT category, native_type, record_id, source, time_raw, rank_raw, tier, count, is_free, is_new, is_gift, time_ms
			FROM records WHERE record_id=?`, seq).Scan(&r.cat, &r.native, &r.recID, &r.src, &r.raw, &r.rank, &r.tier, &r.cnt, &r.free, &r.nw, &r.gift, &r.ms)
		if err != nil {
			t.Fatal(err)
		}
		return r
	}
	checks := []struct {
		seq, cat string
		tier     int
		ms       int64
	}{
		{"10", "special", 3, 1780732100228}, {"11", "rerun", 2, 0}, {"12", "joint", 1, 0},
		{"13", "standard", 0, 1780732100229}, {"14", "beginner", 3, 1780732100230},
		{"15", "E_Future_Type", 3, 1780732100231}, {"9", "weapon", 3, 1780732100232}, {"100", "weapon", 2, 1780732100233},
	}
	for _, c := range checks {
		r := get(c.seq)
		if r.cat != c.cat || r.tier != c.tier || r.ms != c.ms || r.src != "api" || r.cnt != 1 {
			t.Errorf("seq %s：%+v", c.seq, r)
		}
	}
	if r := get("12"); r.gift != 1 || r.raw != "abc" || r.rank != 4 {
		t.Errorf("gift/time_raw/rank_raw：%+v", r)
	}
	if r := get("11"); r.free != 1 {
		t.Errorf("is_free：%+v", r)
	}
	if r := get("10"); r.nw != 1 || r.native != "E_CharacterGachaPoolType_Special" {
		t.Errorf("is_new/native：%+v", r)
	}
	recs, err := st.pulls(1, "")
	if err != nil || len(recs) != want {
		t.Fatalf("pulls: %d %v", len(recs), err)
	}
	if recs[len(recs)-1].Kind != "weapon" || recs[0].Kind != "char" || recs[len(recs)-1].SeqID != "100" {
		t.Errorf("排序或 Kind 錯誤：%+v / %+v", recs[0], recs[len(recs)-1])
	}
	st.db.Close()

	// 備份存在且可讀、筆數與舊表相同
	bk := backups(t, path)
	if len(bk) != 1 {
		t.Fatalf("備份數 = %d", len(bk))
	}
	bdb, err := sql.Open("sqlite", "file:"+filepath.ToSlash(bk[0])+"?mode=ro")
	if err != nil {
		t.Fatal(err)
	}
	if n := count(t, bdb, "pulls"); n != want {
		t.Errorf("備份 pulls = %d", n)
	}
	bdb.Close()

	// 重開：筆數不變、不再備份
	st2, err := openStore(path)
	if err != nil {
		t.Fatal(err)
	}
	if got := count(t, st2.db, "records"); got != want {
		t.Fatalf("重開後 records = %d", got)
	}
	st2.db.Close()
	if n := len(backups(t, path)); n != 1 {
		t.Fatalf("重開後備份數 = %d", n)
	}
}

func TestNewDBNoBackup(t *testing.T) {
	path := filepath.Join(testDir(t), "new.db")
	st, err := openStore(path)
	if err != nil {
		t.Fatal(err)
	}
	var ver int
	st.db.QueryRow(`PRAGMA user_version`).Scan(&ver)
	st.db.Close()
	if ver != 2 || len(backups(t, path)) != 0 {
		t.Fatalf("ver=%d backups=%d", ver, len(backups(t, path)))
	}
}

func TestMigrateFailureKeepsData(t *testing.T) {
	path, want := makeOldDB(t)
	migrateHook = func(string) error { return errors.New("模擬中途失敗") }
	_, err := openStore(path)
	migrateHook = nil
	if err == nil {
		t.Fatal("應回報錯誤")
	}
	db, err := sql.Open("sqlite", "file:"+filepath.ToSlash(path))
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	if n := count(t, db, "pulls"); n != want {
		t.Fatalf("pulls = %d, want %d", n, want)
	}
	var cols int
	db.QueryRow(`SELECT COUNT(*) FROM pragma_table_info('accounts') WHERE name='provider'`).Scan(&cols)
	if cols != 1 {
		t.Fatal("accounts 應維持舊結構")
	}
	if ok, _ := hasTable(db, "records"); ok {
		t.Fatal("records 不應殘留")
	}
	var ver int
	db.QueryRow(`PRAGMA user_version`).Scan(&ver)
	if ver != 0 {
		t.Fatalf("user_version = %d", ver)
	}
}

// 建立只含 Tauri 舊格式 pulls 的暫存庫。
func TestImportLegacyTwice(t *testing.T) {
	path := filepath.Join(testDir(t), "tauri.db")
	db, err := sql.Open("sqlite", "file:"+filepath.ToSlash(path))
	if err != nil {
		t.Fatal(err)
	}
	if _, err := db.Exec(`CREATE TABLE pulls(pool_type TEXT, seq_id TEXT, raw_json TEXT)`); err != nil {
		t.Fatal(err)
	}
	raw, _ := json.Marshal(map[string]any{"poolId": "p", "charName": "甲", "rarity": 6, "seqId": "5", "gachaTs": 1700000000000})
	db.Exec(`INSERT INTO pulls VALUES('character_special','5',?)`, string(raw))
	raw2, _ := json.Marshal(map[string]any{"charName": "乙", "rarity": 4, "gachaTs": 1700000000001})
	db.Exec(`INSERT INTO pulls VALUES('character_standard','6',?)`, string(raw2))
	db.Close()

	st, err := openStore(filepath.Join(testDir(t), "n.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.db.Close()
	id, _ := st.upsertAccount(Account{Provider: "gryphline", RoleID: "r"}, "")
	n, err := st.importLegacy(id, path)
	if err != nil || n != 2 {
		t.Fatalf("n=%d err=%v", n, err)
	}
	if n, _ := st.importLegacy(id, path); n != 0 {
		t.Fatalf("第二次應新增 0，得 %d", n)
	}
	var src, cat string
	st.db.QueryRow(`SELECT source, category FROM records WHERE record_id='6'`).Scan(&src, &cat)
	if src != "tauri-db" || cat != "standard" {
		t.Fatalf("source=%s category=%s", src, cat)
	}
}

func copyFile(t *testing.T, src, dst string) {
	t.Helper()
	in, err := os.Open(src)
	if err != nil {
		t.Fatal(err)
	}
	defer in.Close()
	out, err := os.Create(dst)
	if err != nil {
		t.Fatal(err)
	}
	defer out.Close()
	if _, err := io.Copy(out, in); err != nil {
		t.Fatal(err)
	}
}

func TestRealDataMigration(t *testing.T) {
	fx := os.Getenv("GACHA_FIXTURES")
	if fx == "" {
		t.Skip("未設定 GACHA_FIXTURES")
	}
	tmp := testDir(t)
	dbPath := filepath.Join(tmp, "endfield_gacha_go.db")
	for _, suf := range []string{"", "-wal", "-shm"} {
		if _, err := os.Stat(filepath.Join(fx, "real", "endfield_gacha_go.db"+suf)); err == nil {
			copyFile(t, filepath.Join(fx, "real", "endfield_gacha_go.db"+suf), dbPath+suf)
		}
	}
	tauriPath := filepath.Join(tmp, "tauri_endfield_gacha.db")
	copyFile(t, filepath.Join(fx, "real", "tauri_endfield_gacha.db"), tauriPath)

	st, err := openStore(dbPath)
	if err != nil {
		t.Fatal(err)
	}
	defer st.db.Close()
	if n := count(t, st.db, "records"); n != 277 {
		t.Fatalf("遷移後 %d 筆，預期 277", n)
	}
	for nt, want := range map[string]int{"E_CharacterGachaPoolType_Special": 154, "E_CharacterGachaPoolType_Standard": 23, "weapon_special": 100} {
		var n int
		st.db.QueryRow(`SELECT COUNT(*) FROM records WHERE native_type=?`, nt).Scan(&n)
		if n != want {
			t.Errorf("%s = %d, want %d", nt, n, want)
		}
	}

	// 統計與遷移前基準完全相同
	var base struct {
		Stats json.RawMessage `json:"stats"`
	}
	b, err := os.ReadFile(filepath.Join(fx, "baseline-stats.json"))
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(b, &base); err != nil {
		t.Fatal(err)
	}
	var id int64
	if err := st.db.QueryRow(`SELECT id FROM accounts ORDER BY id LIMIT 1`).Scan(&id); err != nil {
		t.Fatal(err)
	}
	recs, err := st.pulls(id, "")
	if err != nil {
		t.Fatal(err)
	}
	got, _ := json.Marshal(computeStats(recs))
	var a, w any
	json.Unmarshal(got, &a)
	json.Unmarshal(base.Stats, &w)
	ga, _ := json.Marshal(a)
	gw, _ := json.Marshal(w)
	if string(ga) != string(gw) {
		t.Fatalf("統計與基準不同\n得：%s\n基準：%s", ga, gw)
	}

	// 匯入舊 Tauri 資料
	n, err := st.importLegacy(id, tauriPath)
	if err != nil || n != 342 {
		t.Fatalf("匯入新增 %d 筆（err=%v），預期 342", n, err)
	}
	if total := count(t, st.db, "records"); total != 619 {
		t.Fatalf("總數 %d，預期 619", total)
	}
	if n, _ := st.importLegacy(id, tauriPath); n != 0 {
		t.Fatalf("第二次新增 %d，預期 0", n)
	}
}
