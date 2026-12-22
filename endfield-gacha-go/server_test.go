package main

import (
	"database/sql"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"testing"
)

func getAPI(h http.Handler, path, session string) *httptest.ResponseRecorder {
	r := httptest.NewRequest("GET", path, nil)
	if session != "" {
		r.Header.Set("X-Session", session)
	}
	w := httptest.NewRecorder()
	h.ServeHTTP(w, r)
	return w
}

func TestAPIGames(t *testing.T) {
	_, h := testServer(t)
	w := getAPI(h, "/api/games", "sec")
	if w.Code != 200 {
		t.Fatalf("狀態 %d", w.Code)
	}
	var gs []struct {
		ID         string `json:"id"`
		Name       string `json:"name"`
		CanSync    bool   `json:"canSync"`
		Categories []struct {
			NativeType string `json:"nativeType"`
			Name       string `json:"name"`
			PityMax    int    `json:"pityMax"`
		} `json:"categories"`
		Tiers []struct {
			Tier  int    `json:"tier"`
			Rank  int    `json:"rank"`
			Label string `json:"label"`
		} `json:"tiers"`
	}
	if err := json.Unmarshal(w.Body.Bytes(), &gs); err != nil {
		t.Fatal(err)
	}
	ids := []string{}
	for _, g := range gs {
		ids = append(ids, g.ID)
		if g.CanSync != (g.ID != gameSilver) {
			t.Errorf("%s canSync=%v", g.ID, g.CanSync)
		}
	}
	if strings.Join(ids, ",") != "endfield,zzz,hsr,silverpalace" {
		t.Fatalf("遊戲順序 %v", ids)
	}
	names := func(i int) string {
		s := []string{}
		for _, c := range gs[i].Categories {
			s = append(s, c.Name)
		}
		return strings.Join(s, ",")
	}
	if got := names(1); got != "獨家頻段,音擎頻段,常駐頻段,邦布頻段" {
		t.Fatalf("絕區零順序 %s", got)
	}
	if got := names(2); got != "角色活動躍遷,光錐活動躍遷,聯動角色活動躍遷,聯動光錐活動躍遷,群星躍遷" {
		t.Fatalf("星鐵順序 %s", got)
	}
	if got := names(0); !strings.HasPrefix(got, "特許尋訪,重構尋訪,輝光慶典,基礎尋訪,啟程尋訪,") {
		t.Fatalf("終末地順序 %s", got)
	}
	if gs[1].Categories[0].NativeType != "2" || gs[1].Categories[0].PityMax != 90 {
		t.Fatalf("絕區零獨家 %+v", gs[1].Categories[0])
	}
	label := func(i int) string {
		s := []string{}
		for _, x := range gs[i].Tiers {
			s = append(s, x.Label)
		}
		return strings.Join(s, "/")
	}
	if label(0) != "6★/5★/4★" || label(1) != "S/A/B" || label(2) != "5★/4★/3★" {
		t.Fatalf("tier 文字 %s %s %s", label(0), label(1), label(2))
	}
	if gs[1].Tiers[0].Rank != 4 || gs[1].Tiers[0].Tier != 3 {
		t.Fatalf("絕區零 S 級 %+v", gs[1].Tiers[0])
	}
}

func TestAPIRequiresSession(t *testing.T) {
	_, h := testServer(t)
	for _, p := range []string{"/api/games", "/api/accounts", "/api/stats/1", "/api/records/1", "/api/export/1", "/api/sync/status"} {
		if w := getAPI(h, p, ""); w.Code != http.StatusForbidden {
			t.Errorf("%s 無 session 應 403，實際 %d", p, w.Code)
		}
		if w := getAPI(h, p, "wrong"); w.Code != http.StatusForbidden {
			t.Errorf("%s 錯誤 session 應 403，實際 %d", p, w.Code)
		}
	}
	if w := post(h, "/api/import/hoyo", `{}`); w.Code != 200 && w.Code != 400 {
		t.Fatal("帶 session 的匯入應能走到處理器")
	}
	r := httptest.NewRequest("POST", "/api/import/uigf", strings.NewReader(`{"path":"x"}`))
	w := httptest.NewRecorder()
	h.ServeHTTP(w, r)
	if w.Code != http.StatusForbidden {
		t.Fatalf("匯入無 session 應 403，實際 %d", w.Code)
	}
}

// 合成 HoYo 資料庫：絕區零四種卡池故意以邦布、常駐、音擎、獨家的順序出現。
func makeZZZOrderDB(t *testing.T, path string) {
	t.Helper()
	db, err := sql.Open("sqlite", "file:"+filepath.ToSlash(path))
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	stmts := []string{
		"CREATE TABLE HG_GACHA_RECORDS (business INTEGER NOT NULL, uid INTEGER NOT NULL, id TEXT NOT NULL, gacha_type INTEGER NOT NULL, gacha_id INTEGER, rank_type INTEGER NOT NULL, count INTEGER NOT NULL, time TEXT NOT NULL, lang TEXT NOT NULL, name TEXT NOT NULL, item_type TEXT NOT NULL, item_id TEXT NOT NULL, properties TEXT DEFAULT NULL, PRIMARY KEY (business, uid, id, gacha_type))",
		"INSERT INTO HG_GACHA_RECORDS VALUES(2,1001,'1',5,5,4,1,'2025-02-19T22:26:15+08:00','zh-tw','邦布甲','邦布','1',NULL)",
		"INSERT INTO HG_GACHA_RECORDS VALUES(2,1001,'2',1,1,4,1,'2025-02-19T22:26:16+08:00','zh-tw','常駐甲','角色','2',NULL)",
		"INSERT INTO HG_GACHA_RECORDS VALUES(2,1001,'3',3,3,4,1,'2025-02-19T22:26:17+08:00','zh-tw','音擎甲','音擎','3',NULL)",
		"INSERT INTO HG_GACHA_RECORDS VALUES(2,1001,'4',2,2,4,1,'2025-02-19T22:26:18+08:00','zh-tw','獨家甲','角色','4',NULL)",
	}
	for _, q := range stmts {
		if _, err := db.Exec(q); err != nil {
			t.Fatal(err)
		}
	}
}

func TestAPIStatsOrderAndHasUp(t *testing.T) {
	s, h := testServer(t)
	p := filepath.Join(testDir(t), "HoYo.Gacha.v1.db")
	makeZZZOrderDB(t, p)
	if _, err := s.store.importHoyoDB(p); err != nil {
		t.Fatal(err)
	}
	var id string
	if err := s.store.db.QueryRow(`SELECT CAST(id AS TEXT) FROM accounts WHERE game='zzz'`).Scan(&id); err != nil {
		t.Fatal(err)
	}
	w := getAPI(h, "/api/stats/"+id, "sec")
	if w.Code != 200 {
		t.Fatalf("狀態 %d %s", w.Code, w.Body.String())
	}
	var raw []map[string]any
	if err := json.Unmarshal(w.Body.Bytes(), &raw); err != nil {
		t.Fatal(err)
	}
	order := []string{}
	for _, m := range raw {
		order = append(order, m["name"].(string))
	}
	if strings.Join(order, ",") != "獨家頻段,音擎頻段,常駐頻段,邦布頻段" {
		t.Fatalf("統計順序 %v", order)
	}
	for _, m := range raw {
		if _, ok := m["hasUp"]; !ok && m["poolType"] != "1" && m["poolType"] != "5" {
			t.Errorf("%v 應有 hasUp 欄位", m["name"])
		}
		for _, k := range []string{"six", "five", "four", "sixList", "pity", "pityMax", "avgSix"} {
			if _, ok := m[k]; !ok {
				t.Errorf("%v 缺少 %s", m["name"], k)
			}
		}
	}
	// 獨家頻段必為有 UP 名單的卡池
	if raw[0]["hasUp"] != true {
		t.Fatalf("獨家頻段 hasUp=%v", raw[0]["hasUp"])
	}
}

func TestIndexEmbedded(t *testing.T) {
	_, h := testServer(t)
	r := httptest.NewRequest("GET", "/", nil)
	w := httptest.NewRecorder()
	h.ServeHTTP(w, r)
	body := w.Body.String()
	if w.Code != 200 || !strings.Contains(body, "抽卡統計") || !strings.Contains(body, "/api/games") {
		t.Fatalf("首頁 %d", w.Code)
	}
	if strings.Contains(body, "__SESSION__") || !strings.Contains(body, `"sec"`) {
		t.Fatal("session 應被注入")
	}
	for _, bad := range []string{"http://", "https://", "src=\"//", "href=\"//", "@import"} {
		if strings.Contains(body, bad) {
			t.Errorf("首頁不應含外部資源 %q", bad)
		}
	}
	if strings.Contains(body, "<script src") || strings.Contains(body, "<link") {
		t.Error("不應有外部腳本或樣式")
	}
}
