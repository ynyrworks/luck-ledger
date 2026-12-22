package main

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"
)

var pngHeader = []byte("\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00")

// fakeGet 依網址回傳固定內容，模擬各來源的 JSON 格式。
func fakeGet(files map[string]string) func(context.Context, string) ([]byte, error) {
	return func(_ context.Context, url string) ([]byte, error) {
		if b, ok := files[url]; ok {
			return []byte(b), nil
		}
		return nil, errors.New("404 " + url)
	}
}

func TestFetchCatalogParsers(t *testing.T) {
	ctx := context.Background()
	ef, err := fetchEndfieldCatalog(ctx, fakeGet(map[string]string{
		arkMetaBase + "endfield/data/characters.json": `[{"id":"chr_0004_pelica","name":{"zh-tw":"佩麗卡","en-us":"Perlica"},"rarity":5,"assets":{"icon":"endfield/images/character/icon/chr_0004_pelica.png"}},{"id":"chr_x","name":{},"rarity":3,"assets":{"icon":"a.png"}}]`,
		arkMetaBase + "endfield/data/weapons.json":    `[{"id":"wpn_1","name":{"zh-tw":"武器甲"},"rarity":6,"assets":{"icon":"endfield/images/weapon/icon/wpn_1.png"}}]`,
	}))
	if err != nil || len(ef) != 2 || ef[0].Names[0] != "佩麗卡" || ef[1].Kind != "weapon" {
		t.Fatalf("終末地 %v %+v", err, ef)
	}
	hsr, err := fetchHSRCatalog(ctx, fakeGet(map[string]string{
		starRailBase + "index_new/cht/characters.json":  `{"1102":{"id":"1102","name":"希兒","rarity":5,"icon":"icon/character/1102.png"}}`,
		starRailBase + "index_new/cht/light_cones.json": `{"23001":{"id":"23001","name":"於夜色中","rarity":5,"icon":"icon/light_cone/23001.png"},"20000":{"id":"20000","name":"x","rarity":3,"icon":"i.png"}}`,
		starRailBase + "index_new/en/characters.json":   `{"1102":{"id":"1102","name":"Seele","rarity":5,"icon":"icon/character/1102.png"}}`,
		starRailBase + "index_new/en/light_cones.json":  `{}`,
	}))
	if err != nil || len(hsr) != 2 {
		t.Fatalf("星鐵 %v %+v", err, hsr)
	}
	for _, e := range hsr {
		if e.ID == "1102" && strings.Join(e.Names, ",") != "希兒,Seele" {
			t.Errorf("星鐵名稱 %v", e.Names)
		}
	}
	zzz, err := fetchZZZCatalog(ctx, fakeGet(map[string]string{
		enkaStoreBase + "locs.json":    `{"zh-tw":{"Avatar_A":"艾蓮","W_1":"深海訪客"},"en":{"Avatar_A":"Ellen"}}`,
		enkaStoreBase + "avatars.json": `{"1191":{"Name":"Avatar_A","Rarity":4,"CircleIcon":"/ui/zzz/c.png","Image":"/ui/zzz/i.png"}}`,
		enkaStoreBase + "weapons.json": `{"14119":{"ItemName":"W_1","Rarity":4,"ImagePath":"/ui/zzz/w.png"},"12001":{"ItemName":"x","Rarity":2,"ImagePath":"/ui/zzz/b.png"}}`,
	}))
	if err != nil || len(zzz) != 2 {
		t.Fatalf("絕區零 %v %+v", err, zzz)
	}
	for _, e := range zzz {
		if e.ID == "1191" && (e.URL != enkaUIBase+"/ui/zzz/c.png" || e.Names[0] != "艾蓮") {
			t.Errorf("絕區零代理人 %+v", e)
		}
	}
}

func TestIconDownloadCacheAndServe(t *testing.T) {
	var mu sync.Mutex
	var headers []http.Header
	up := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		mu.Lock()
		headers = append(headers, r.Header.Clone())
		mu.Unlock()
		switch r.URL.Path {
		case "/a.png":
			w.Write(pngHeader)
		case "/html.png":
			w.Write([]byte("<html>not an image</html>"))
		default:
			http.NotFound(w, r)
		}
	}))
	defer up.Close()
	old := iconSources[gameHSR]
	t.Cleanup(func() { iconSources[gameHSR] = old })
	iconSources[gameHSR] = &iconSource{Game: gameHSR, Name: "測試", Fetch: func(ctx context.Context, get func(context.Context, string) ([]byte, error)) ([]iconEntry, error) {
		return []iconEntry{
			{ID: "1102", Names: []string{"希兒"}, Rarity: 5, Kind: "char", URL: up.URL + "/a.png"},
			{ID: "9", Names: []string{"壞圖"}, Rarity: 5, Kind: "char", URL: up.URL + "/html.png"},
			{ID: "8", Names: []string{"不存在"}, Rarity: 4, Kind: "weapon", URL: up.URL + "/missing.png"},
		}, nil
	}}
	s, h := testServer(t)
	if w := post(h, "/api/icons/hsr/download", ""); w.Code != 200 {
		t.Fatalf("下載 %d %s", w.Code, w.Body)
	}
	deadline := time.Now().Add(10 * time.Second)
	for {
		st := s.icons().status(gameHSR)
		if j, _ := st["job"].(*iconJob); j != nil && !j.Running {
			if j.Done != 3 || j.Failed != 2 {
				t.Fatalf("進度 %+v", j)
			}
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("下載逾時")
		}
		time.Sleep(20 * time.Millisecond)
	}
	for _, hd := range headers {
		if hd.Get("Cookie") != "" || hd.Get("Authorization") != "" || hd.Get("Referer") != "" ||
			hd.Get("User-Agent") != "gacha-stats-icon-cache/1.0" {
			t.Errorf("請求帶了不該帶的標頭：%v", hd)
		}
	}
	w := getAPI(h, "/api/icons/hsr", "sec")
	var st struct {
		Cached int               `json:"cached"`
		Failed int               `json:"failed"`
		ByID   map[string]string `json:"byId"`
		ByName map[string]string `json:"byName"`
	}
	if err := json.Unmarshal(w.Body.Bytes(), &st); err != nil {
		t.Fatal(err)
	}
	if st.Cached != 1 || st.Failed != 2 || st.ByID["1102"] != "char_1102.png" || st.ByName["希兒"] != "char_1102.png" {
		t.Fatalf("狀態 %+v", st)
	}
	if w := getAPI(h, "/icons/hsr/char_1102.png", ""); w.Code != 200 || !strings.HasPrefix(w.Header().Get("Content-Type"), "image/png") {
		t.Fatalf("取圖 %d %s", w.Code, w.Header())
	}
	for _, bad := range []string{"/icons/hsr/index.json", "/icons/hsr/..%2Fx.png", "/icons/silverpalace/a.png", "/icons/hsr/char_9.png"} {
		if w := getAPI(h, bad, ""); w.Code != 404 {
			t.Errorf("%s 應為 404，得 %d", bad, w.Code)
		}
	}
	// 第二次下載不重抓已存在的檔案
	before := len(headers)
	if err := s.icons().download(gameHSR); err != nil {
		t.Fatal(err)
	}
	for j := s.icons().status(gameHSR)["job"].(*iconJob); j.Running; j = s.icons().status(gameHSR)["job"].(*iconJob) {
		time.Sleep(20 * time.Millisecond)
	}
	mu.Lock()
	again := len(headers) - before
	mu.Unlock()
	if again != 2 {
		t.Errorf("第二次應只重試兩個失敗項，實際請求 %d 次", again)
	}
	if _, err := os.Stat(filepath.Join(s.baseDir, "cache", "icons", "hsr", "char_9.png")); err == nil {
		t.Error("非圖片內容不應寫入快取")
	}
}

func TestIconStatusSources(t *testing.T) {
	_, h := testServer(t)
	w := getAPI(h, "/api/icons/silverpalace", "sec")
	if w.Code != 200 || !strings.Contains(w.Body.String(), `"available":true`) || !strings.Contains(w.Body.String(), "官網") {
		t.Fatalf("白銀之城應有官網來源：%s", w.Body)
	}
	if w := post(h, "/api/icons/nosuchgame/download", ""); w.Code == 200 {
		t.Errorf("不認得的遊戲不應能下載，得 %d", w.Code)
	}
	if w := getAPI(h, "/api/icons/hsr", ""); w.Code != 403 {
		t.Errorf("圖鑑狀態需要工作階段，得 %d", w.Code)
	}
}

func TestSilverCatalog(t *testing.T) {
	got := silverNameVariants("『灰姑娘』")
	if strings.Join(got, ",") != "『灰姑娘』,灰姑娘" {
		t.Errorf("灰姑娘：%v", got)
	}
	got = silverNameVariants("馨西亞二世·千金")
	if strings.Join(got, ",") != "馨西亞二世·千金,馨西亞二世" {
		t.Errorf("馨西亞：%v", got)
	}
	got = silverNameVariants("紅薔薇・舞者")
	if strings.Join(got, ",") != "紅薔薇・舞者,紅薔薇" {
		t.Errorf("紅薔薇：%v", got)
	}
	list, err := fetchSilverCatalog(context.Background(), nil)
	if err != nil || len(list) != 20 {
		t.Fatalf("%d %v", len(list), err)
	}
	seen := map[string]string{}
	for _, e := range list {
		if iconFileName(&e) == "" || !strings.HasPrefix(e.URL, silverNuxt+"char_avatar_") {
			t.Errorf("項目不合法：%+v", e)
		}
		for _, n := range e.Names {
			if o, ok := seen[n]; ok {
				t.Errorf("名稱 %s 同時對應 %s 與 %s", n, o, e.ID)
			}
			seen[n] = e.ID
		}
	}
	if _, ok := seen["偵探"]; ok {
		t.Error("偵探有兩個造型，不應列入")
	}
}

func TestZZZBangbooCatalog(t *testing.T) {
	body := `[{"name":"Ariel","slug":"ariel","page_href":"/bangboo/54023","has_asset":true},
		{"name":"X","slug":"x","page_href":"/bangboo/54099","has_asset":false},
		{"name":"Bad","slug":"../bad","page_href":"/bangboo/1","has_asset":true}]`
	get := func(_ context.Context, u string) ([]byte, error) {
		if u != zzzdleBase+"bangboo_raw.json" {
			t.Fatalf("意外的網址 %s", u)
		}
		return []byte(body), nil
	}
	list, err := fetchZZZBangboo(context.Background(), get)
	if err != nil || len(list) != 1 {
		t.Fatalf("%v %v", list, err)
	}
	if e := list[0]; e.ID != "54023" || e.Kind != "bangboo" || e.URL != zzzdleBase+"icons/ariel.webp" || iconFileName(&e) != "bangboo_54023.webp" {
		t.Errorf("%+v", e)
	}
}

func TestTrendBuckets(t *testing.T) {
	recs := []Record{
		{GachaTs: "2026-01-31 23:59:59", Tier: 3},
		{GachaTs: "2026/02/01 00:00:01", Tier: 1},
		{GachaTs: "2026-02-03 10:00:00", Tier: 2},
		{GachaTs: "2026-02-03 11:00:00", Tier: 0},
		{GachaTs: "2026-02-03 11:00:00", Tier: 3, Gift: true},
		{GachaTs: "", Tier: 1},
	}
	ms := time.Date(2026, 3, 5, 12, 0, 0, 0, time.Local).UnixMilli()
	recs = append(recs, Record{GachaTs: "", TimeMs: ms, Tier: 1})
	tr := computeTrend(recs)
	if tr.Unknown != 1 {
		t.Errorf("未知時間 %d", tr.Unknown)
	}
	got := []string{}
	for _, m := range tr.Months {
		got = append(got, m.Key)
	}
	if strings.Join(got, ",") != "2026-01,2026-02,2026-03" {
		t.Fatalf("月份 %v", got)
	}
	feb := tr.Months[1]
	if feb.Total != 3 || feb.T1 != 1 || feb.T2 != 1 || feb.T0 != 1 || feb.T3 != 0 {
		t.Errorf("二月 %+v（贈禮不應計入）", feb)
	}
	if len(tr.Days) != 4 || tr.Days[2].Key != "2026-02-03" || tr.Days[2].Total != 2 {
		t.Errorf("每日 %+v", tr.Days)
	}
}
