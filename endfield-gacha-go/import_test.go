package main

import (
	"crypto/sha256"
	"database/sql"
	"encoding/hex"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
	"time"
)

func newTestStore(t *testing.T) *Store {
	t.Helper()
	st, err := openStore(filepath.Join(testDir(t), "t.db"))
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { st.db.Close() })
	return st
}

// makeHoyoDB 建立合成的 HoYo 資料庫。
func makeHoyoDB(t *testing.T, path string) {
	t.Helper()
	db, err := sql.Open("sqlite", "file:"+filepath.ToSlash(path))
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	stmts := []string{
		"CREATE TABLE HG_GACHA_RECORDS (business INTEGER NOT NULL, uid INTEGER NOT NULL, id TEXT NOT NULL, gacha_type INTEGER NOT NULL, gacha_id INTEGER, rank_type INTEGER NOT NULL, count INTEGER NOT NULL, time TEXT NOT NULL, lang TEXT NOT NULL, name TEXT NOT NULL, item_type TEXT NOT NULL, item_id TEXT NOT NULL, properties TEXT DEFAULT NULL, PRIMARY KEY (business, uid, id, gacha_type))",
		"INSERT INTO HG_GACHA_RECORDS VALUES(2,1001,'100',2,5,4,1,'2025-02-19T22:26:15+08:00','zh-tw','甲','角色','11',NULL)",
		"INSERT INTO HG_GACHA_RECORDS VALUES(2,1001,'101',2,5,3,1,'2025-02-19T22:26:16+08:00','zh-tw','乙','音擎','12',NULL)",
		"INSERT INTO HG_GACHA_RECORDS VALUES(1,2002,'200',11,3001,5,1,'2025-03-01T00:00:00+08:00','zh-tw','丙','角色','1005',NULL)",
		"INSERT INTO HG_GACHA_RECORDS VALUES(0,3003,'300',301,1,5,1,'2025-03-01T00:00:00+08:00','zh-tw','丁','角色','x',NULL)",
		"INSERT INTO HG_GACHA_RECORDS VALUES(3,4004,'400',1,1,5,1,'2025-03-01T00:00:00+08:00','zh-tw','戊','角色','y',NULL)",
	}
	for _, q := range stmts {
		if _, err := db.Exec(q); err != nil {
			t.Fatal(err)
		}
	}
}

func TestImportHoyoSynthetic(t *testing.T) {
	st := newTestStore(t)
	p := filepath.Join(testDir(t), "HoYo.Gacha.v1.db")
	makeHoyoDB(t, p)
	res, err := st.importHoyoDB(p)
	if err != nil {
		t.Fatal(err)
	}
	if res.Added[gameZZZ] != 2 || res.Added[gameHSR] != 1 {
		t.Fatalf("新增 %v", res.Added)
	}
	if res.Skipped["business:0"] != 1 || res.Skipped["business:3"] != 1 {
		t.Fatalf("略過 %v", res.Skipped)
	}
	var cat, nt, pool, src, raw, tr string
	var tier, rank, cnt int
	var ms int64
	err = st.db.QueryRow(`SELECT category, native_type, pool_id, source, raw_json, time_raw, tier, rank_raw, count, time_ms
		FROM records WHERE record_id='100'`).Scan(&cat, &nt, &pool, &src, &raw, &tr, &tier, &rank, &cnt, &ms)
	if err != nil {
		t.Fatal(err)
	}
	if cat != "special" || nt != "2" || pool != "5" || src != "hoyo-db" || tier != 3 || rank != 4 || cnt != 1 ||
		tr != "2025-02-19T22:26:15+08:00" || ms != 1739975175000 || !strings.Contains(raw, `"id":"100"`) {
		t.Fatalf("欄位不符 %s %s %s %s %d %d %d %d %s", cat, nt, pool, src, tier, rank, cnt, ms, raw)
	}
	var roleID string
	if err := st.db.QueryRow(`SELECT role_id FROM accounts WHERE game='hsr' AND uid='2002'`).Scan(&roleID); err != nil || roleID != "2002" {
		t.Fatalf("帳號 %q %v", roleID, err)
	}
	res, err = st.importHoyoDB(p)
	if err != nil || res.Added[gameZZZ] != 0 || res.Added[gameHSR] != 0 {
		t.Fatalf("重跑 %v %v", res, err)
	}
	if n := count(t, st.db, "accounts"); n != 2 {
		t.Fatalf("帳號數 %d", n)
	}
}

func writeFile(t *testing.T, content string) string {
	t.Helper()
	p := filepath.Join(testDir(t), "u.json")
	if err := os.WriteFile(p, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
	return p
}

func TestImportUIGFSynthetic(t *testing.T) {
	st := newTestStore(t)
	// 數字型 uid、數字型欄位、時區 +8；hk4e 略過
	p := writeFile(t, `{"info":{"version":"v4.2"},
	"nap":[{"uid":1001,"timezone":8,"lang":"zh-tw","list":[
		{"gacha_id":0,"gacha_type":2,"item_id":11,"count":1,"time":"2025-02-19 22:26:15","name":"甲","item_type":"角色","rank_type":4,"id":100}]}],
	"hkrpg":[{"uid":"2002","timezone":"-5","list":[
		{"gacha_type":"11","rank_type":"5","id":"200","time":"2025-03-01 00:00:00"}]}],
	"hk4e":[{"uid":"9","timezone":8,"list":[{"id":"1","gacha_type":"301","rank_type":"5"},{"id":"2","gacha_type":"301","rank_type":"4"}]}]}`)
	res, err := st.importUIGF(p)
	if err != nil {
		t.Fatal(err)
	}
	if res.Added[gameZZZ] != 1 || res.Added[gameHSR] != 1 || res.Skipped["hk4e"] != 2 {
		t.Fatalf("結果 %+v", res)
	}
	var ms int64
	var src string
	st.db.QueryRow(`SELECT time_ms, source FROM records WHERE record_id='100'`).Scan(&ms, &src)
	if ms != 1739975175000 || src != "uigf" { // 與 HoYo 的 +08:00 同一時刻
		t.Fatalf("時區換算 %d %s", ms, src)
	}
	st.db.QueryRow(`SELECT time_ms FROM records WHERE record_id='200'`).Scan(&ms)
	if ms != 1740805200000 { // 2025-03-01 00:00 UTC-5 = 05:00 UTC
		t.Fatalf("負時區換算 %d", ms)
	}
	// 同一 uid 與 HoYo 資料庫共用帳號並去重
	hp := filepath.Join(testDir(t), "HoYo.Gacha.v1.db")
	makeHoyoDB(t, hp)
	res, err = st.importHoyoDB(hp)
	if err != nil {
		t.Fatal(err)
	}
	// zzz 的 id=100 已存在，只新增 101；hsr 的 200 已存在，新增 0
	if res.Added[gameZZZ] != 1 || res.Added[gameHSR] != 0 {
		t.Fatalf("共用去重 %v", res.Added)
	}
	if n := count(t, st.db, "accounts"); n != 2 {
		t.Fatalf("同 uid 應共用帳號，實際 %d", n)
	}
}

func TestImportUIGFRejects(t *testing.T) {
	st := newTestStore(t)
	cases := map[string]string{
		"版本": `{"info":{"version":"v3.0"},"nap":[]}`,
		"缺id": `{"info":{"version":"v4.0"},"nap":[{"uid":1,"timezone":8,"list":[
			{"gacha_type":"2","rank_type":"4","id":"1"},{"gacha_type":"2","rank_type":"4"}]}]}`,
		"缺rank": `{"info":{"version":"v4.0"},"nap":[{"uid":1,"timezone":8,"list":[{"gacha_type":"2","id":"1"}]}]}`,
		"壞json": `{"info":`,
	}
	for name, c := range cases {
		_, err := st.importUIGF(writeFile(t, c))
		if err == nil {
			t.Fatalf("%s：應回傳錯誤", name)
		}
		if name == "版本" && !strings.Contains(err.Error(), "v3.0") {
			t.Fatalf("版本錯誤訊息 %v", err)
		}
	}
	if n := count(t, st.db, "records"); n != 0 {
		t.Fatalf("被拒絕的檔案不應寫入，實際 %d", n)
	}
	if n := count(t, st.db, "accounts"); n != 0 {
		t.Fatalf("被拒絕的檔案不應建帳號，實際 %d", n)
	}
}

func fileHash(t *testing.T, p string) string {
	t.Helper()
	b, err := os.ReadFile(p)
	if err != nil {
		t.Fatal(err)
	}
	h := sha256.Sum256(b)
	return hex.EncodeToString(h[:])
}

func listDir(t *testing.T, d string) string {
	t.Helper()
	es, err := os.ReadDir(d)
	if err != nil {
		t.Fatal(err)
	}
	var names []string
	for _, e := range es {
		names = append(names, e.Name())
	}
	return strings.Join(names, ",")
}

func TestRealHoyoImport(t *testing.T) {
	fx := os.Getenv("GACHA_FIXTURES")
	if fx == "" {
		t.Skip("未設定 GACHA_FIXTURES")
	}
	tmp := testDir(t)
	src := filepath.Join(tmp, "src")
	os.MkdirAll(src, 0o755)
	hp := filepath.Join(src, "HoYo.Gacha.v1.db")
	copyFile(t, filepath.Join(fx, "real", "HoYo.Gacha.v1.db"), hp)
	before, dirBefore := fileHash(t, hp), listDir(t, src)

	st := newTestStore(t)
	res, err := st.importHoyoDB(hp)
	if err != nil {
		t.Fatal(err)
	}
	t.Logf("匯入結果 %+v", res)
	if res.Added[gameZZZ] != 3934 || res.Added[gameHSR] != 2103 {
		t.Fatalf("新增 %v，預期 zzz 3934、hsr 2103", res.Added)
	}
	res, err = st.importHoyoDB(hp)
	if err != nil || res.Added[gameZZZ]+res.Added[gameHSR] != 0 {
		t.Fatalf("重跑 %v %v", res, err)
	}
	if fileHash(t, hp) != before || listDir(t, src) != dirBefore {
		t.Fatalf("原檔或原資料夾被改動：%s -> %s", dirBefore, listDir(t, src))
	}

	var id int64
	if err := st.db.QueryRow(`SELECT id FROM accounts WHERE game='zzz'`).Scan(&id); err != nil {
		t.Fatal(err)
	}
	recs, err := st.pulls(id, "")
	if err != nil {
		t.Fatal(err)
	}
	got := map[string]int{}
	for _, p := range computeStats(recs) {
		got[p.PoolType] = p.Six
	}
	want := map[string]int{"2": 31, "3": 10, "1": 7, "5": 22}
	for k, w := range want {
		if got[k] != w {
			t.Errorf("絕區零類型 %s 金級 %d，預期 %d", k, got[k], w)
		}
	}
}

func TestRealUIGFImport(t *testing.T) {
	fx := os.Getenv("GACHA_FIXTURES")
	if fx == "" {
		t.Skip("未設定 GACHA_FIXTURES")
	}
	tmp := testDir(t)
	hp := filepath.Join(tmp, "HoYo.Gacha.v1.db")
	copyFile(t, filepath.Join(fx, "real", "HoYo.Gacha.v1.db"), hp)
	files, _ := filepath.Glob(filepath.Join(fx, "real", "HoYo.Gacha_Uigf_*.json"))
	if len(files) < 2 {
		t.Fatalf("找不到兩份 UIGF，實際 %d", len(files))
	}
	var cps []string
	for _, f := range files {
		c := filepath.Join(tmp, filepath.Base(f))
		copyFile(t, f, c)
		cps = append(cps, c)
	}

	// 先匯資料庫再匯 UIGF
	st := newTestStore(t)
	if _, err := st.importHoyoDB(hp); err != nil {
		t.Fatal(err)
	}
	for _, c := range cps {
		res, err := st.importUIGF(c)
		if err != nil {
			t.Fatal(err)
		}
		t.Logf("資料庫後匯入 %s：新增 %v", filepath.Base(c), res.Added)
		if res.Added[gameZZZ] != 0 {
			t.Errorf("%s：先匯資料庫後 UIGF 新增 %d，預期 0", filepath.Base(c), res.Added[gameZZZ])
		}
	}

	// 空資料庫直接匯
	st2 := newTestStore(t)
	res, err := st2.importUIGF(cps[0])
	if err != nil {
		t.Fatal(err)
	}
	if res.Added[gameZZZ] != 2721 {
		t.Fatalf("空庫匯入新增 %d，預期 2721", res.Added[gameZZZ])
	}
	res, err = st2.importUIGF(cps[1])
	if err != nil {
		t.Fatal(err)
	}
	if res.Added[gameZZZ] != 0 {
		t.Fatalf("第二份新增 %d，預期 0", res.Added[gameZZZ])
	}
}

func TestImportBadTimeRejected(t *testing.T) {
	st := newTestStore(t)
	p := filepath.Join(testDir(t), "HoYo.Gacha.v1.db")
	makeHoyoDB(t, p)
	db, err := sql.Open("sqlite", "file:"+filepath.ToSlash(p))
	if err != nil {
		t.Fatal(err)
	}
	if _, err := db.Exec(`UPDATE HG_GACHA_RECORDS SET time='不是時間' WHERE id='101'`); err != nil {
		t.Fatal(err)
	}
	db.Close()
	if _, err := st.importHoyoDB(p); err == nil || !strings.Contains(err.Error(), "time 格式錯誤") {
		t.Fatalf("HoYo 壞 time 應整批失敗：%v", err)
	}
	if _, err := st.importUIGF(writeFile(t, `{"info":{"version":"v4.0"},"nap":[{"uid":1,"timezone":8,"list":[
		{"gacha_type":"2","rank_type":"4","id":"1","time":"2025-02-19 22:26:15"},
		{"gacha_type":"2","rank_type":"4","id":"2","time":"壞掉"}]}]}`)); err == nil || !strings.Contains(err.Error(), "time 格式錯誤") {
		t.Fatalf("UIGF 壞 time 應整批失敗：%v", err)
	}
	if n := count(t, st.db, "records"); n != 0 {
		t.Fatalf("不應寫入任何紀錄，實際 %d", n)
	}
	if n := count(t, st.db, "accounts"); n != 0 {
		t.Fatalf("不應建立帳號，實際 %d", n)
	}
}

func testServer(t *testing.T) (*server, http.Handler) {
	st := newTestStore(t)
	s := &server{store: st, sync: &syncer{store: st}, secret: "sec", baseDir: testDir(t)}
	return s, s.routes()
}

func post(h http.Handler, path, body string) *httptest.ResponseRecorder {
	r := httptest.NewRequest("POST", path, strings.NewReader(body))
	r.Header.Set("X-Session", "sec")
	w := httptest.NewRecorder()
	h.ServeHTTP(w, r)
	return w
}

func TestRequireEndfieldRejectsZZZ(t *testing.T) {
	s, h := testServer(t)
	p := filepath.Join(testDir(t), "HoYo.Gacha.v1.db")
	makeHoyoDB(t, p)
	if _, err := s.store.importHoyoDB(p); err != nil {
		t.Fatal(err)
	}
	var id int64
	if err := s.store.db.QueryRow(`SELECT id FROM accounts WHERE game='zzz'`).Scan(&id); err != nil {
		t.Fatal(err)
	}
	if err := requireEndfield(Account{Game: gameZZZ}, "同步"); err == nil {
		t.Fatal("zzz 應被擋下")
	}
	if err := requireEndfield(Account{Game: gameEndfield}, "同步"); err != nil {
		t.Fatal(err)
	}
	// 任務 7：絕區零已可同步；只有沒有同步功能的遊戲才會被擋
	t.Setenv("USERPROFILE", testDir(t))
	w := post(h, "/api/sync/"+strconv.FormatInt(id, 10), `{}`)
	if w.Code != 200 {
		t.Fatalf("同步 %d %s", w.Code, w.Body.String())
	}
	for i := 0; i < 200 && !s.sync.status().Finished; i++ {
		time.Sleep(10 * time.Millisecond)
	}
	if st := s.sync.status(); !strings.Contains(st.Error, "資料夾") {
		t.Fatalf("找不到資料夾時應提示填資料夾：%+v", st)
	}
	w = post(h, "/api/import/"+strconv.FormatInt(id, 10), `{"path":"x.db"}`)
	if w.Code != 400 || !strings.Contains(w.Body.String(), "不支援匯入舊 Tauri 資料庫") {
		t.Fatalf("舊匯入 %d %s", w.Code, w.Body.String())
	}
}

func TestImportRoutes(t *testing.T) {
	s, h := testServer(t)
	enc := func(p string) string { b, _ := json.Marshal(map[string]string{"path": p}); return string(b) }
	hp := filepath.Join(testDir(t), "HoYo.Gacha.v1.db")
	makeHoyoDB(t, hp)
	if w := post(h, "/api/import/hoyo", enc(hp)); w.Code != 200 || !strings.Contains(w.Body.String(), "zzz") {
		t.Fatalf("hoyo 成功 %d %s", w.Code, w.Body.String())
	}
	if w := post(h, "/api/import/hoyo", enc(filepath.Join(testDir(t), "none.db"))); w.Code != 400 {
		t.Fatalf("hoyo 失敗 %d %s", w.Code, w.Body.String())
	}
	up := writeFile(t, `{"info":{"version":"v4.0"},"nap":[{"uid":7,"timezone":8,"list":[{"gacha_type":"2","rank_type":"4","id":"9","time":"2025-02-19 22:26:15"}]}]}`)
	if w := post(h, "/api/import/uigf", enc(up)); w.Code != 200 {
		t.Fatalf("uigf 成功 %d %s", w.Code, w.Body.String())
	}
	if w := post(h, "/api/import/uigf", enc("")); w.Code != 400 {
		t.Fatalf("uigf 失敗 %d %s", w.Code, w.Body.String())
	}
	// 舊路由 /api/import/{id} 仍可用：終末地帳號 + 不存在的檔案 -> 走到 importLegacy 而非被 hoyo/uigf 吃掉
	id, err := s.store.upsertAccount(Account{Provider: "intl", UID: "1", RoleID: "1", Game: gameEndfield}, "tok")
	if err != nil {
		t.Fatal(err)
	}
	w := post(h, "/api/import/"+strconv.FormatInt(id, 10), enc(filepath.Join(testDir(t), "none.db")))
	if w.Code == 404 || w.Code == 405 || strings.Contains(w.Body.String(), "不支援") {
		t.Fatalf("舊路由 %d %s", w.Code, w.Body.String())
	}
	if !strings.Contains(w.Body.String(), "error") {
		t.Fatalf("舊路由應因檔案不存在回傳錯誤 %d %s", w.Code, w.Body.String())
	}
}
