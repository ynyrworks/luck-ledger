package main

import (
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"
)

const fakeAuthkey = "test-authkey-not-real"

// ---- 假伺服器 ----

type fakeHoyo struct {
	mu   sync.Mutex
	reqs []string                       // "kind/type/end_id"
	data map[string]map[string][]fakeIt // authkey -> "kind/type" -> 由新到舊的項目
	// fail 可針對請求回傳非 0 retcode；ok 為 true 時以 retcode/msg 回應。
	fail func(kind, typ, endID string) (retcode int, msg string, ok bool)
	// 最近一次請求收到的查詢參數
	lastQuery map[string]string
}

type fakeIt struct{ ID, UID, Type, Rank, Time, Name string }

func (f *fakeHoyo) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	q := r.URL.Query()
	kind := "log"
	if strings.HasSuffix(r.URL.Path, "/getLdGachaLog") {
		kind = "ld"
	}
	typ := q.Get("gacha_type")
	if typ == "" {
		typ = q.Get("real_gacha_type")
	}
	endID := q.Get("end_id")
	f.mu.Lock()
	f.reqs = append(f.reqs, kind+"/"+typ+"/"+endID)
	f.lastQuery = map[string]string{}
	for k := range q {
		f.lastQuery[k] = q.Get(k)
	}
	f.mu.Unlock()
	w.Header().Set("Content-Type", "application/json")
	if f.fail != nil {
		if rc, msg, ok := f.fail(kind, typ, endID); ok {
			json.NewEncoder(w).Encode(map[string]any{"retcode": rc, "message": msg, "data": nil})
			return
		}
	}
	items := f.data[q.Get("authkey")][kind+"/"+typ]
	size, _ := strconv.Atoi(q.Get("size"))
	if size <= 0 || size > 20 {
		size = 20
	}
	var list []map[string]string
	for _, it := range items {
		if endID != "" && endID != "0" && it.ID >= endID {
			continue
		}
		if len(list) >= size {
			break
		}
		list = append(list, map[string]string{
			"uid": it.UID, "id": it.ID, "gacha_id": "2001", "gacha_type": it.Type, "item_id": "1001",
			"count": "1", "time": it.Time, "name": it.Name, "item_type": "角色", "rank_type": it.Rank, "lang": "zh-tw",
		})
	}
	json.NewEncoder(w).Encode(map[string]any{"retcode": 0, "message": "OK", "data": map[string]any{"list": list, "region": "x"}})
}

func (f *fakeHoyo) requests() []string {
	f.mu.Lock()
	defer f.mu.Unlock()
	return append([]string(nil), f.reqs...)
}

func (f *fakeHoyo) reset() {
	f.mu.Lock()
	f.reqs = nil
	f.mu.Unlock()
}

// genItems 產生 n 筆由新到舊的項目，id 為 base+n ... base+1。
func genItems(uid, typ string, base, n int, rank string) []fakeIt {
	var out []fakeIt
	for i := n; i >= 1; i-- {
		out = append(out, fakeIt{ID: strconv.Itoa(base + i), UID: uid, Type: typ, Rank: rank,
			Time: "2025-03-01 12:00:00", Name: "項目" + strconv.Itoa(i)})
	}
	return out
}

func startFake(t *testing.T, f *fakeHoyo) {
	t.Helper()
	srv := httptest.NewServer(f)
	oldBase, oldSleep := hoyoBaseOverride, sleepFn
	hoyoBaseOverride = srv.URL
	sleepFn = func(time.Duration) {}
	t.Cleanup(func() {
		srv.Close()
		hoyoBaseOverride, sleepFn = oldBase, oldSleep
	})
}

// ---- 假遊戲資料夾 ----

const hsrHost = "public-operation-hkrpg-sg.hoyoverse.com"

func cacheURLKey(game, host, authkey string) string {
	biz, typ := "hkrpg_global", "gacha_type=11"
	if game == gameZZZ {
		biz, typ = "nap_global", "real_gacha_type=2"
	}
	return "1/0/https://" + host + "/common/gacha_record/api/getGachaLog?authkey_ver=1&sign_type=2&auth_appid=webview_gacha&" +
		typ + "&game_biz=" + biz + "&region=prod_official_asia&lang=zh-tw&authkey=" + authkey
}

// makeGameFolder 建立 <root>/webCaches/2.1.0.0/Cache/Cache_Data 並寫入合成快取，回傳 root。
func makeGameFolder(t *testing.T, ents []fakeEntry) string {
	t.Helper()
	heads := make([]int, len(ents))
	for i := range ents {
		heads[i] = i
		ents[i].next = -1
	}
	src := buildFakeCache(t, ents, heads)
	root := testDir(t)
	dst := filepath.Join(root, "webCaches", "2.1.0.0", "Cache", "Cache_Data")
	if err := os.MkdirAll(dst, 0o755); err != nil {
		t.Fatal(err)
	}
	// 較舊版本資料夾（空的）不應被選中
	os.MkdirAll(filepath.Join(root, "webCaches", "1.9.0.0", "Cache", "Cache_Data"), 0o755)
	for _, n := range []string{"index", "data_1", "data_2"} {
		b, _ := os.ReadFile(filepath.Join(src, n))
		if err := os.WriteFile(filepath.Join(dst, n), b, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	return root
}

func oneKeyFolder(t *testing.T, game, authkey string) string {
	host := hsrHost
	if game == gameZZZ {
		host = "public-operation-nap-sg.hoyoverse.com"
	}
	return makeGameFolder(t, []fakeEntry{{key: cacheURLKey(game, host, authkey), creation: chromiumTime(time.Now().Unix())}})
}

// newGameAcc 以匯入方式建立帳號（與 HoYo.Gacha 匯入的帳號相同：server=”、role_id=uid）。
func newGameAcc(t *testing.T, st *Store, game, uid string, rows ...importRow) Account {
	t.Helper()
	if len(rows) == 0 {
		rows = []importRow{{Game: game, UID: uid, NativeType: "99", RecordID: "1", Rank: 1, Count: 1}}
	}
	if err := st.importRows(rows, "hoyo-db", newImportResult()); err != nil {
		t.Fatal(err)
	}
	var id int64
	if err := st.db.QueryRow(`SELECT id FROM accounts WHERE game=? AND uid=?`, game, uid).Scan(&id); err != nil {
		t.Fatal(err)
	}
	a, err := st.account(id)
	if err != nil {
		t.Fatal(err)
	}
	return a
}

func countRecords(t *testing.T, st *Store, accID int64, where string) int {
	t.Helper()
	var n int
	if err := st.db.QueryRow(`SELECT COUNT(*) FROM records WHERE account_id=? `+where, accID).Scan(&n); err != nil {
		t.Fatal(err)
	}
	return n
}

// assertNoAuthkey 確認資料庫的紀錄與帳號欄位不含假 authkey。
func assertNoAuthkey(t *testing.T, st *Store) {
	t.Helper()
	p := "%" + fakeAuthkey + "%"
	var n int
	if err := st.db.QueryRow(`SELECT COUNT(*) FROM records WHERE raw_json LIKE ? OR extra_json LIKE ? OR item_name LIKE ? OR time_raw LIKE ? OR source LIKE ?`,
		p, p, p, p, p).Scan(&n); err != nil || n != 0 {
		t.Fatalf("紀錄含有 authkey：%d %v", n, err)
	}
	if err := st.db.QueryRow(`SELECT COUNT(*) FROM accounts WHERE extra_json LIKE ? OR nickname LIKE ?`, p, p).Scan(&n); err != nil || n != 0 {
		t.Fatalf("帳號含有 authkey：%d %v", n, err)
	}
}

func hsrFullData() map[string][]fakeIt {
	uid := "800000001"
	return map[string][]fakeIt{
		"log/11": genItems(uid, "11", 1000, 25, "3"),
		"log/12": genItems(uid, "12", 2000, 3, "4"),
		"log/1":  genItems(uid, "1", 3000, 2, "3"),
		"ld/21":  genItems(uid, "21", 4000, 2, "5"),
		"ld/22":  genItems(uid, "22", 5000, 1, "3"),
	}
}

// ---- 白名單 ----

func TestHoyoURLWhitelist(t *testing.T) {
	good := "https://" + hsrHost + "/common/gacha_record/api/getGachaLog?authkey_ver=1&sign_type=2&auth_appid=webview_gacha&gacha_type=11&game_biz=hkrpg_global&region=prod_official_asia&lang=zh-tw&authkey=" + fakeAuthkey
	if u, ok := parseHoyoURL(gameHSR, "1/0/"+good, 5); !ok || u.Zone != "global" || u.Authkey != fakeAuthkey || u.GachaType != "11" {
		t.Fatalf("合法網址應通過：%+v %v", u, ok)
	}
	if _, ok := parseHoyoURL(gameHSR, strings.Replace(good, "hoyoverse.com", "mihoyo.com", 1), 0); !ok {
		t.Fatal("mihoyo.com 子網域應通過")
	}
	bad := map[string]string{
		"http":                    strings.Replace(good, "https://", "http://", 1),
		"其他網域":                    strings.Replace(good, hsrHost, "evil.example", 1),
		"mihoyo.com.evil.example": strings.Replace(good, hsrHost, "mihoyo.com.evil.example", 1),
		"hoyoverse.com 當前綴":       strings.Replace(good, hsrHost, "hoyoverse.com.evil.example", 1),
		"userinfo 偽裝":             strings.Replace(good, "https://", "https://x.hoyoverse.com@evil.example/", 1),
		"參數裡帶網域":                  "https://evil.example/?u=.mihoyo.com&" + strings.SplitN(good, "?", 2)[1],
		"根網域本身":                   strings.Replace(good, hsrHost, "hoyoverse.com", 1),
		"auth_appid 錯":            strings.Replace(good, "webview_gacha", "other", 1),
		"缺 authkey":               strings.Replace(good, "&authkey="+fakeAuthkey, "", 1),
		"遊戲不符":                    strings.Replace(good, "hkrpg_global", "nap_global", 1),
		"未知伺服器":                   strings.Replace(good, "hkrpg_global", "hkrpg_moon", 1),
		"參數含特殊字元":                 strings.Replace(good, "zh-tw", "zh%26x%3D1", 1),
	}
	for name, raw := range bad {
		if _, ok := parseHoyoURL(gameHSR, raw, 0); ok {
			t.Errorf("%s：應被丟棄", name)
		}
	}
	if _, ok := parseHoyoURL(gameZZZ, good, 0); ok {
		t.Error("星鐵網址不可用於絕區零")
	}
	// 沒有覆寫時，請求主機只會是內建的白名單端點
	for _, g := range []string{gameHSR, gameZZZ} {
		for _, z := range []string{"cn", "global"} {
			for _, ld := range []bool{false, true} {
				ep, ok := hoyoEndpoint(g, z, ld)
				if !ok {
					continue
				}
				host := strings.TrimPrefix(ep, "https://")
				host = host[:strings.Index(host, "/")]
				if !hostAllowed(host) {
					t.Errorf("端點主機不在白名單：%s", host)
				}
			}
		}
	}
}

func TestResolveCacheDirAndURLs(t *testing.T) {
	root := makeGameFolder(t, []fakeEntry{
		{key: cacheURLKey(gameHSR, hsrHost, "k-old"), creation: chromiumTime(1_700_000_000)},
		{key: cacheURLKey(gameHSR, hsrHost, "k-new"), creation: chromiumTime(1_760_000_000)},
		{key: cacheURLKey(gameHSR, "evil.example", "k-evil"), creation: chromiumTime(1_770_000_000)},
		{key: "x/" + strings.Repeat("z", 200), creation: chromiumTime(1_770_000_000)},
	})
	urls, st, err := findHoyoURLs(gameHSR, root)
	if err != nil {
		t.Fatal(err)
	}
	if st.Entries != 4 || st.Passed != 2 || len(urls) != 2 || urls[0].Authkey != "k-new" || urls[1].Authkey != "k-old" {
		t.Fatalf("網址應過濾並由新到舊：%+v %+v", urls, st)
	}
	for _, p := range []string{filepath.Join(root, "webCaches"), filepath.Join(root, "webCaches", "2.1.0.0", "Cache", "Cache_Data")} {
		if us, _, err := findHoyoURLs(gameHSR, p); err != nil || len(us) != 2 {
			t.Fatalf("%s：%v %d", p, err, len(us))
		}
	}
	if _, _, err := findHoyoURLs(gameHSR, testDir(t)); err == nil || !strings.Contains(err.Error(), "webCaches") {
		t.Fatalf("沒有 webCaches 應回傳中文錯誤：%v", err)
	}
	if _, _, err := findHoyoURLs(gameHSR, filepath.Join(root, "nope")); err == nil {
		t.Fatal("資料夾不存在應回傳錯誤")
	}
}

// ---- 同步 ----

func syncOnce(t *testing.T, st *Store, acc Account, folder string) (*syncer, int, error) {
	t.Helper()
	s := &syncer{store: st}
	n, err := s.runHoyo(acc, folder)
	return s, n, err
}

func TestHoyoSyncIncremental(t *testing.T) {
	f := &fakeHoyo{data: map[string]map[string][]fakeIt{fakeAuthkey: hsrFullData()}}
	startFake(t, f)
	st := newTestStore(t)
	acc := newGameAcc(t, st, gameHSR, "800000001")
	folder := oneKeyFolder(t, gameHSR, fakeAuthkey)

	_, n, err := syncOnce(t, st, acc, folder)
	if err != nil {
		t.Fatal(err)
	}
	if n != 25+3+2+2+1 {
		t.Fatalf("第一次應新增 33 筆，得到 %d", n)
	}
	if got := countRecords(t, st, acc.ID, `AND source='api'`); got != 33 {
		t.Fatalf("source=api 應 33 筆，得到 %d", got)
	}
	var cat string
	var tier int
	if err := st.db.QueryRow(`SELECT category, tier FROM records WHERE account_id=? AND native_type='21' LIMIT 1`, acc.ID).Scan(&cat, &tier); err != nil || cat != "special_collab" || tier != 3 {
		t.Fatalf("21 池欄位 %q %d %v", cat, tier, err)
	}
	// 星鐵聯動池（21、22）走 Ld API、其餘走一般 API
	sawLd := false
	for _, r := range f.requests() {
		p := strings.Split(r, "/")
		isLd := p[1] == "21" || p[1] == "22"
		if isLd != (p[0] == "ld") {
			t.Fatalf("請求走錯 API：%s", r)
		}
		sawLd = sawLd || isLd
	}
	if !sawLd {
		t.Fatal("沒有請求聯動 API")
	}
	if v, _ := st.accountExtra(acc.ID, "dataFolder"); v != folder {
		t.Fatalf("帶了資料夾應存入 extra_json：%q", v)
	}

	// 第二次：碰到已知 id 就停止，新增 0；每個類型只請求一頁
	f.reset()
	_, n, err = syncOnce(t, st, acc, folder)
	if err != nil || n != 0 {
		t.Fatalf("重跑應新增 0：%d %v", n, err)
	}
	if got := len(f.requests()); got != 5 {
		t.Fatalf("重跑每類型只應請求 1 頁（共 5），實際 %d：%v", got, f.requests())
	}
	// 伺服器多一筆新紀錄 -> 只新增 1 筆
	f.data[fakeAuthkey]["log/11"] = append([]fakeIt{{ID: "1026", UID: "800000001", Type: "11", Rank: "5", Time: "2025-04-01 00:00:00", Name: "新"}}, f.data[fakeAuthkey]["log/11"]...)
	_, n, err = syncOnce(t, st, acc, folder)
	if err != nil || n != 1 {
		t.Fatalf("應只新增 1 筆：%d %v", n, err)
	}
	assertNoAuthkey(t, st)
	if f.lastQuery["game_biz"] != "hkrpg_global" || f.lastQuery["authkey"] != fakeAuthkey || f.lastQuery["end_id"] == "" {
		t.Fatalf("請求參數 %v", f.lastQuery)
	}
}

func TestHoyoSyncZZZParams(t *testing.T) {
	uid := "1300000001"
	f := &fakeHoyo{data: map[string]map[string][]fakeIt{fakeAuthkey: {"log/2": genItems(uid, "2", 100, 2, "4")}}}
	startFake(t, f)
	st := newTestStore(t)
	acc := newGameAcc(t, st, gameZZZ, uid)
	_, n, err := syncOnce(t, st, acc, oneKeyFolder(t, gameZZZ, fakeAuthkey))
	if err != nil || n != 2 {
		t.Fatalf("zzz 應新增 2：%d %v", n, err)
	}
	if f.lastQuery["real_gacha_type"] == "" || f.lastQuery["game_biz"] != "nap_global" {
		t.Fatalf("zzz 請求參數 %v", f.lastQuery)
	}
	var tier int
	st.db.QueryRow(`SELECT tier FROM records WHERE account_id=? AND record_id='101'`, acc.ID).Scan(&tier)
	if tier != 3 {
		t.Fatalf("S 級 tier 應為 3：%d", tier)
	}
}

func TestHoyoSyncAfterImportKeepsOldRecords(t *testing.T) {
	uid := "800000001"
	f := &fakeHoyo{data: map[string]map[string][]fakeIt{fakeAuthkey: {"log/11": genItems(uid, "11", 1000, 5, "3")}}}
	startFake(t, f)
	st := newTestStore(t)
	// 匯入：id 1001~1003（伺服器仍有）與 900（伺服器已不再回傳的舊紀錄）
	var rows []importRow
	for _, id := range []string{"1001", "1002", "1003", "900"} {
		rows = append(rows, importRow{Game: gameHSR, UID: uid, NativeType: "11", RecordID: id, Name: "舊" + id, Rank: 3, Count: 1,
			TimeRaw: "2025-01-01T00:00:00+08:00", Raw: `{"id":"` + id + `"}`})
	}
	acc := newGameAcc(t, st, gameHSR, uid, rows...)
	_, n, err := syncOnce(t, st, acc, oneKeyFolder(t, gameHSR, fakeAuthkey))
	if err != nil || n != 2 {
		t.Fatalf("匯入後同步應只新增 1004、1005：%d %v", n, err)
	}
	var name string
	if err := st.db.QueryRow(`SELECT item_name FROM records WHERE account_id=? AND record_id='900'`, acc.ID).Scan(&name); err != nil || name != "舊900" {
		t.Fatalf("伺服器不再回傳的舊紀錄必須保留：%q %v", name, err)
	}
	if got := countRecords(t, st, acc.ID, `AND native_type='11' AND source='hoyo-db'`); got != 4 {
		t.Fatalf("匯入的紀錄不可被更新或刪除：%d", got)
	}
	if got := countRecords(t, st, acc.ID, `AND native_type='11'`); got != 6 {
		t.Fatalf("總數應為 6：%d", got)
	}
}

func TestHoyoSyncUIDMismatch(t *testing.T) {
	f := &fakeHoyo{data: map[string]map[string][]fakeIt{fakeAuthkey: {"log/11": genItems("999999999", "11", 1000, 3, "3")}}}
	startFake(t, f)
	st := newTestStore(t)
	acc := newGameAcc(t, st, gameHSR, "800000001")
	before := countRecords(t, st, acc.ID, "")
	_, n, err := syncOnce(t, st, acc, oneKeyFolder(t, gameHSR, fakeAuthkey))
	if err == nil || !strings.Contains(err.Error(), "不符") || n != 0 {
		t.Fatalf("uid 不符應中止：%d %v", n, err)
	}
	if countRecords(t, st, acc.ID, "") != before {
		t.Fatal("uid 不符不可寫入任何資料")
	}
	var accs int
	st.db.QueryRow(`SELECT COUNT(*) FROM accounts`).Scan(&accs)
	if accs != 1 {
		t.Fatalf("帳號數 %d", accs)
	}
}

func TestHoyoSyncEmptyThenNextURL(t *testing.T) {
	uid := "800000001"
	f := &fakeHoyo{data: map[string]map[string][]fakeIt{
		"key-newer": {}, // 較新的網址：全部空結果，不算驗證通過
		"key-older": {"log/11": genItems(uid, "11", 1000, 2, "3")},
	}}
	startFake(t, f)
	st := newTestStore(t)
	acc := newGameAcc(t, st, gameHSR, uid)
	folder := makeGameFolder(t, []fakeEntry{
		{key: cacheURLKey(gameHSR, hsrHost, "key-newer"), creation: chromiumTime(1_760_000_100)},
		{key: cacheURLKey(gameHSR, hsrHost, "key-older"), creation: chromiumTime(1_760_000_000)},
	})
	_, n, err := syncOnce(t, st, acc, folder)
	if err != nil || n != 2 {
		t.Fatalf("空結果應改試下一個網址：%d %v", n, err)
	}
}

func TestHoyoSyncAuthkeyExpiredNoRetry(t *testing.T) {
	f := &fakeHoyo{
		data: map[string]map[string][]fakeIt{},
		fail: func(kind, typ, endID string) (int, string, bool) { return -101, "authkey timeout " + fakeAuthkey, true },
	}
	startFake(t, f)
	sleeps := 0
	sleepFn = func(time.Duration) { sleeps++ }
	st := newTestStore(t)
	acc := newGameAcc(t, st, gameHSR, "800000001")
	_, n, err := syncOnce(t, st, acc, oneKeyFolder(t, gameHSR, fakeAuthkey))
	if !errors.Is(err, ErrAuthkeyExpired) || n != 0 {
		t.Fatalf("-101 應回傳過期錯誤：%d %v", n, err)
	}
	if !strings.Contains(err.Error(), "在遊戲內開啟一次抽卡紀錄頁") || strings.Contains(err.Error(), fakeAuthkey) {
		t.Fatalf("錯誤訊息 %v", err)
	}
	if got := len(f.requests()); got != 1 || sleeps != 0 {
		t.Fatalf("-101 不可重試：請求 %d 次、等待 %d 次", got, sleeps)
	}
	// 訊息含 authkey 字樣也視為過期（不看 retcode）
	f.fail = func(kind, typ, endID string) (int, string, bool) { return -5, "invalid authkey", true }
	if _, _, err := syncOnce(t, st, acc, oneKeyFolder(t, gameHSR, fakeAuthkey)); !errors.Is(err, ErrAuthkeyExpired) {
		t.Fatalf("訊息含 authkey 應視為過期：%v", err)
	}
}

func TestHoyoTooFrequent(t *testing.T) {
	f := &fakeHoyo{
		data: map[string]map[string][]fakeIt{},
		fail: func(kind, typ, endID string) (int, string, bool) { return -110, "visit too frequently", true },
	}
	startFake(t, f)
	sleeps := 0
	sleepFn = func(time.Duration) { sleeps++ }
	u, ok := parseHoyoURL(gameHSR, cacheURLKey(gameHSR, hsrHost, fakeAuthkey), 0)
	if !ok {
		t.Fatal("測試網址應合法")
	}
	_, err := hoyoFetchPage(gameHSR, u, false, "11", "0")
	if !errors.Is(err, ErrTooFrequent) {
		t.Fatalf("-110 應回傳 ErrTooFrequent：%v", err)
	}
	if len(f.requests()) != maxAttempts || sleeps != maxAttempts-1 {
		t.Fatalf("應重試 %d 次：請求 %d、等待 %d", maxAttempts, len(f.requests()), sleeps)
	}
	if strings.Contains(err.Error(), fakeAuthkey) {
		t.Fatal("錯誤含 authkey")
	}
}

func TestHoyoSyncMidwayFailureKeepsFetched(t *testing.T) {
	uid := "800000001"
	f := &fakeHoyo{data: map[string]map[string][]fakeIt{fakeAuthkey: {
		"log/11": genItems(uid, "11", 1000, 30, "3"),
		"log/12": genItems(uid, "12", 2000, 2, "4"),
	}}}
	// 類型 11 的第二頁失敗（訊息不可含 "authkey" 字樣，否則會被視為過期）
	f.fail = func(kind, typ, endID string) (int, string, bool) {
		if typ == "11" && endID != "0" {
			return -999, "boom", true
		}
		return 0, "", false
	}
	startFake(t, f)
	st := newTestStore(t)
	acc := newGameAcc(t, st, gameHSR, uid)
	s, n, err := syncOnce(t, st, acc, oneKeyFolder(t, gameHSR, fakeAuthkey))
	if err != nil {
		t.Fatalf("單一類型失敗只應警告：%v", err)
	}
	if n != 20+2 {
		t.Fatalf("第一頁的 20 筆與 12 池的 2 筆應已存下：%d", n)
	}
	w := s.status().Warnings
	if len(w) != 1 || !strings.Contains(w[0], "角色活動躍遷") || strings.Contains(w[0], fakeAuthkey) {
		t.Fatalf("警告 %v", w)
	}
	assertNoAuthkey(t, st)
}

func TestHoyoRawJSONRedacted(t *testing.T) {
	uid := "800000001"
	items := genItems(uid, "11", 1000, 1, "3")
	items[0].Name = "回顯" + fakeAuthkey
	f := &fakeHoyo{data: map[string]map[string][]fakeIt{fakeAuthkey: {"log/11": items}}}
	startFake(t, f)
	u, _ := parseHoyoURL(gameHSR, cacheURLKey(gameHSR, hsrHost, fakeAuthkey), 0)
	rows, _, err := hoyoFetchType(gameHSR, u, uid, false, "11", map[string]bool{}, nil)
	if err != nil || len(rows) != 1 {
		t.Fatalf("%d %v", len(rows), err)
	}
	if strings.Contains(rows[0].Raw, fakeAuthkey) || !strings.Contains(rows[0].Raw, "***") {
		t.Fatalf("raw_json 應遮蔽 authkey：%s", rows[0].Raw)
	}
}

func TestHoyoNoAuthkeyInErrors(t *testing.T) {
	// 伺服器不可連線時，網路錯誤不可帶出含 authkey 的網址
	srv := httptest.NewServer(http.NotFoundHandler())
	base := srv.URL
	srv.Close()
	oldBase, oldSleep := hoyoBaseOverride, sleepFn
	hoyoBaseOverride, sleepFn = base, func(time.Duration) {}
	defer func() { hoyoBaseOverride, sleepFn = oldBase, oldSleep }()
	u, _ := parseHoyoURL(gameHSR, cacheURLKey(gameHSR, hsrHost, fakeAuthkey), 0)
	_, err := hoyoFetchPage(gameHSR, u, false, "11", "0")
	if err == nil || strings.Contains(err.Error(), fakeAuthkey) || strings.Contains(err.Error(), "authkey=") {
		t.Fatalf("錯誤應存在且不含 authkey：%v", err)
	}
	// 其他 retcode 的訊息回顯也被遮蔽
	f := &fakeHoyo{fail: func(kind, typ, endID string) (int, string, bool) { return -7, "bad " + fakeAuthkey, true }}
	startFake(t, f)
	_, err = hoyoFetchPage(gameHSR, u, false, "11", "0")
	if err == nil || strings.Contains(err.Error(), fakeAuthkey) {
		t.Fatalf("回顯應被遮蔽：%v", err)
	}
}

func TestHoyoBrokenCacheNoPanic(t *testing.T) {
	root := testDir(t)
	dst := filepath.Join(root, "webCaches", "1.0.0", "Cache", "Cache_Data")
	os.MkdirAll(dst, 0o755)
	os.WriteFile(filepath.Join(dst, "index"), []byte("garbage"), 0o644)
	st := newTestStore(t)
	acc := newGameAcc(t, st, gameHSR, "800000001")
	_, _, err := syncOnce(t, st, acc, root)
	if err == nil || !strings.Contains(err.Error(), "快取") {
		t.Fatalf("壞快取應回傳繁中錯誤：%v", err)
	}
}

func TestHoyoPaginationSleep(t *testing.T) {
	uid := "800000001"
	f := &fakeHoyo{data: map[string]map[string][]fakeIt{fakeAuthkey: {"log/11": genItems(uid, "11", 1000, 130, "3")}}}
	startFake(t, f)
	sleeps := 0
	sleepFn = func(d time.Duration) {
		if d == hoyoPageSleep {
			sleeps++
		}
	}
	u, _ := parseHoyoURL(gameHSR, cacheURLKey(gameHSR, hsrHost, fakeAuthkey), 0)
	rows, seen, err := hoyoFetchType(gameHSR, u, uid, false, "11", map[string]bool{}, nil)
	if err != nil || !seen || len(rows) != 130 {
		t.Fatalf("%d %v %v", len(rows), seen, err)
	}
	// 7 頁有資料 + 第 8 頁空：第 5 頁前暫停 500ms 一次
	if sleeps != 1 {
		t.Fatalf("每 5 頁應暫停一次：%d", sleeps)
	}
}

// ---- 資料夾定位與儲存 ----

func TestHoyoResolveFolder(t *testing.T) {
	st := newTestStore(t)
	acc := newGameAcc(t, st, gameHSR, "800000001")
	s := &syncer{store: st}
	oldLL := localLowDir
	defer func() { localLowDir = oldLL }()
	ll := testDir(t)
	localLowDir = func() string { return ll }

	// 沒帶、沒存、沒 Player.log -> 繁中錯誤
	if _, err := s.resolveFolder(acc, ""); err == nil || !strings.Contains(err.Error(), "遊戲資料夾") {
		t.Fatalf("應提示填資料夾：%v", err)
	}
	// 由 Player.log 定位
	game := filepath.Join(testDir(t), "Games")
	data := filepath.Join(game, "StarRail_Data")
	os.MkdirAll(data, 0o755)
	os.WriteFile(filepath.Join(game, "StarRail.exe"), []byte("x"), 0o644)
	logDir := filepath.Join(ll, "Cognosphere", "Star Rail")
	os.MkdirAll(logDir, 0o755)
	line := "[Subsystems] Discovering subsystems at path " + filepath.ToSlash(data) + "/UnitySubsystems\n"
	os.WriteFile(filepath.Join(logDir, "Player.log"), []byte("noise\n"+line), 0o644)
	got, err := s.resolveFolder(acc, "")
	if err != nil || filepath.Clean(got) != filepath.Clean(data) {
		t.Fatalf("定位失敗：%q %v", got, err)
	}
	// 主程式不存在 -> 不採用
	os.Remove(filepath.Join(game, "StarRail.exe"))
	if _, err := s.resolveFolder(acc, ""); err == nil {
		t.Fatal("沒有主程式不應採用")
	}
	// 帶了 -> 存起來；之後沒帶就用已存值
	if _, err := s.resolveFolder(acc, `"`+data+`"`); err != nil {
		t.Fatal(err)
	}
	got, err = s.resolveFolder(acc, "")
	if err != nil || got != data {
		t.Fatalf("應使用已存值：%q %v", got, err)
	}
	if _, err := s.resolveFolder(acc, filepath.Join(testDir(t), "none")); err == nil {
		t.Fatal("不存在的資料夾應回傳錯誤")
	}
	// extra_json 保留其他欄位
	if err := st.setAccountExtra(acc.ID, "other", "v"); err != nil {
		t.Fatal(err)
	}
	if v, _ := st.accountExtra(acc.ID, "dataFolder"); v != data {
		t.Fatalf("dataFolder 被覆蓋：%q", v)
	}
}

// ---- 真實快取（只讀；只印數量）----

func TestHoyoRealCacheReadOnly(t *testing.T) {
	if os.Getenv("GACHA_HOYO_FOLDER_ZZZ") == "" && os.Getenv("GACHA_HOYO_FOLDER_HSR") == "" {
		t.Skip("未設定 GACHA_HOYO_FOLDER_ZZZ / GACHA_HOYO_FOLDER_HSR")
	}
	for _, c := range []struct{ env, game string }{{"GACHA_HOYO_FOLDER_ZZZ", gameZZZ}, {"GACHA_HOYO_FOLDER_HSR", gameHSR}} {
		folder := os.Getenv(c.env)
		if folder == "" {
			t.Logf("%s 未設定，略過", c.env)
			continue
		}
		urls, st, err := findHoyoURLs(c.game, folder)
		if err != nil {
			t.Fatalf("%s：無法解析快取：%v", c.game, err)
		}
		if st.Entries == 0 {
			t.Fatalf("%s：快取沒有任何長 key entry", c.game)
		}
		t.Logf("%s：長 key entry %d 個，通過白名單 %d 個", c.game, st.Entries, len(urls))
	}
}

func TestHoyoEndpointFullURL(t *testing.T) {
	old := hoyoBaseOverride
	hoyoBaseOverride = ""
	defer func() { hoyoBaseOverride = old }()
	cases := []struct {
		game, region string
		ld           bool
		want         string
		ok           bool
	}{
		{gameHSR, "cn", false, "https://public-operation-hkrpg.mihoyo.com/common/hkrpg_gacha_record/api/getGachaLog", true},
		{gameHSR, "global", false, "https://public-operation-hkrpg-sg.hoyoverse.com/common/hkrpg_gacha_record/api/getGachaLog", true},
		{gameHSR, "cn", true, "https://public-operation-hkrpg.mihoyo.com/common/hkrpg_gacha_record/api/getLdGachaLog", true},
		{gameHSR, "global", true, "https://public-operation-hkrpg-sg.hoyoverse.com/common/hkrpg_gacha_record/api/getLdGachaLog", true},
		{gameZZZ, "cn", false, "https://public-operation-nap.mihoyo.com/common/gacha_record/api/getGachaLog", true},
		{gameZZZ, "global", false, "https://public-operation-nap-sg.hoyoverse.com/common/gacha_record/api/getGachaLog", true},
		{gameZZZ, "cn", true, "", false},
	}
	for _, c := range cases {
		got, ok := hoyoEndpoint(c.game, c.region, c.ld)
		if ok != c.ok || got != c.want {
			t.Errorf("%s/%s/ld=%v: got %q,%v want %q,%v", c.game, c.region, c.ld, got, ok, c.want, c.ok)
		}
	}
}
