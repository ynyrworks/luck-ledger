package main

// 物品頭像快取：使用者按下「下載圖片」時，依遊戲把整份圖鑑的頭像下載到 exe 旁的 cache/icons/<遊戲>/，
// 之後完全離線讀取。下載的是整份圖鑑（不是只抓自己抽到的），請求不帶 UID、token、Cookie 或任何個人資料，
// 對外只會看出「有人下載了這款遊戲的圖鑑」。圖片版權屬各遊戲公司，只存在本機快取，不進版控。
//
// 來源（皆為公開資料庫，只讀取 JSON 與圖片，不使用其程式碼）：
//   - 終末地：bhaoo/ArkMetaData（bhaoo/endfield-gacha 內建的資料源）
//   - 星穹鐵道：Mar-7th/StarRailRes（AGPL-3.0 資料庫；僅下載圖片與索引，不併入程式碼）
//   - 絕區零：EnkaNetwork/API-docs 的 store/zzz 索引，圖片取自 enka.network/ui/zzz；
//     邦布取自 Gaiiiaaa-GH/ZZZdle-Assets（以物品 ID 對應，非商業同人用途）
//   - 白銀之城：官網「角色介紹」頁的頭像（2026-12-22 逐一點選核對名稱的網址快照，見 silverRoles）

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"time"
)

// iconEntry 為圖鑑中的一個物品。
type iconEntry struct {
	ID     string   `json:"id"`
	Names  []string `json:"names"`
	Rarity int      `json:"rarity"` // 原始星級
	Kind   string   `json:"kind"`   // char / weapon
	URL    string   `json:"url"`
	File   string   `json:"file,omitempty"` // 已下載的檔名
}

// iconSource 描述一款遊戲的圖鑑來源。
type iconSource struct {
	Game  string
	Name  string // 來源名稱（顯示用）
	Home  string // 來源網址（顯示用）
	Note  string
	Gap   time.Duration // >0 時逐一下載，每張間隔這麼久（官網等非圖床來源放慢）
	Fetch func(ctx context.Context, get func(ctx context.Context, url string) ([]byte, error)) ([]iconEntry, error)
}

var iconSources = map[string]*iconSource{}

func init() {
	iconSources[gameEndfield] = &iconSource{Game: gameEndfield, Name: "bhaoo/ArkMetaData",
		Home: "https://github.com/bhaoo/ArkMetaData", Fetch: fetchEndfieldCatalog}
	iconSources[gameHSR] = &iconSource{Game: gameHSR, Name: "Mar-7th/StarRailRes",
		Home: "https://github.com/Mar-7th/StarRailRes", Note: "AGPL-3.0 資料庫，只下載圖片與索引", Fetch: fetchHSRCatalog}
	iconSources[gameZZZ] = &iconSource{Game: gameZZZ, Name: "EnkaNetwork API-docs（store/zzz）",
		Home: "https://github.com/EnkaNetwork/API-docs", Note: "邦布取自 Gaiiiaaa-GH/ZZZdle-Assets，以物品 ID 對應", Fetch: fetchZZZCatalog}
	iconSources[gameSilver] = &iconSource{Game: gameSilver, Name: "白銀之城官網角色介紹",
		Home: "https://silverpalace.elementagames.com/zh-tw/roles", Note: "只有官網列出的角色，不含偵探與獨白；官網改版後網址可能失效", Gap: 600 * time.Millisecond, Fetch: fetchSilverCatalog}
}

const (
	arkMetaBase   = "https://raw.githubusercontent.com/bhaoo/ArkMetaData/refs/heads/main/"
	starRailBase  = "https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/"
	enkaStoreBase = "https://raw.githubusercontent.com/EnkaNetwork/API-docs/master/store/zzz/"
	enkaUIBase    = "https://enka.network"
	zzzdleBase    = "https://raw.githubusercontent.com/Gaiiiaaa-GH/ZZZdle-Assets/master/bangboo/"
	silverNuxt    = "https://silverpalace.elementagames.com/_nuxt/"
)

// silverRoles 為官網角色介紹頁的頭像與名稱（2026-12-22 以無頭瀏覽器逐一點選頭像，讀名稱圖的 alt 核對）。
// 偵探有兩個造型且名稱相同，無法對應抽卡紀錄，不列入。
var silverRoles = []struct{ No, File, Name string }{
	{"2", "char_avatar_2.dLIV1OzQ.png", "阿芙·女僕"},
	{"3", "char_avatar_3.BuJVHaW_.png", "爾閣・酒保"},
	{"4", "char_avatar_4.DmxszYUP.png", "『灰姑娘』"},
	{"5", "char_avatar_5.b4q62fU7.png", "馨西亞二世·千金"},
	{"6", "char_avatar_6.D1huW33M.png", "法索·醫生"},
	{"7", "char_avatar_7.1UWBWFae.png", "勞倫·警長"},
	{"8", "char_avatar_8.DxzG8jvh.png", "紅薔薇・舞者"},
	{"9", "char_avatar_9.B4t25PrS.png", "庫拉蒂・騎士"},
	{"10", "char_avatar_10.CildvPpc.png", "雷可司・督察"},
	{"11", "char_avatar_11.mUa5Ow0l.png", "邊沁・祕書"},
	{"12", "char_avatar_12.998u-Cgy.png", "格林・記者"},
	{"13", "char_avatar_13.Duk6F9wW.png", "咯噔隊長・維修工"},
	{"14", "char_avatar_14.uFJLrMud.png", "古科・學徒"},
	{"15", "char_avatar_15.C7pZ7kgh.png", "摩戈・守墓人"},
	{"16", "char_avatar_16.CK5RYbwG.png", "考狄萊・壞學生"},
	{"17", "char_avatar_17.w985Utsj.png", "梭閃・信使"},
	{"18", "char_avatar_18.Bz6k2jM8.png", "菲斯・招待"},
	{"19", "char_avatar_19.Cmtx-1_u.png", "藍舌・軍師"},
	{"20", "char_avatar_20.Cx3UGiaN.png", "汀思黎・優等生"},
	{"21", "char_avatar_21.BShCw0tw.png", "絆生・清道夫"},
}

// silverNameVariants 回傳名稱的比對寫法：完整名稱、去掉『』「」、以及「・」前的角色名。
func silverNameVariants(full string) []string {
	out := []string{full}
	add := func(v string) {
		v = strings.TrimSpace(v)
		for _, x := range out {
			if x == v {
				return
			}
		}
		if v != "" {
			out = append(out, v)
		}
	}
	bare := strings.NewReplacer("『", "", "』", "", "「", "", "」", "").Replace(full)
	add(bare)
	if i := strings.IndexAny(bare, "・·‧"); i > 0 {
		add(bare[:i])
	}
	return out
}

func fetchSilverCatalog(ctx context.Context, get func(context.Context, string) ([]byte, error)) ([]iconEntry, error) {
	out := make([]iconEntry, 0, len(silverRoles))
	for _, r := range silverRoles {
		out = append(out, iconEntry{ID: "role" + r.No, Kind: "char", URL: silverNuxt + r.File, Names: silverNameVariants(r.Name)})
	}
	return out, nil
}

// fetchZZZBangboo 讀 ZZZdle-Assets 的邦布清單；page_href 的數字就是抽卡紀錄的物品 ID。
func fetchZZZBangboo(ctx context.Context, get func(context.Context, string) ([]byte, error)) ([]iconEntry, error) {
	body, err := get(ctx, zzzdleBase+"bangboo_raw.json")
	if err != nil {
		return nil, err
	}
	var rows []struct {
		Name     string `json:"name"`
		Slug     string `json:"slug"`
		PageHref string `json:"page_href"`
		HasAsset bool   `json:"has_asset"`
	}
	if err := json.Unmarshal(body, &rows); err != nil {
		return nil, fmt.Errorf("邦布清單格式不符：%w", err)
	}
	var out []iconEntry
	for _, r := range rows {
		id := strings.TrimPrefix(r.PageHref, "/bangboo/")
		if !r.HasAsset || r.Slug == "" || id == "" || strings.ContainsAny(id, "/?#") || !safeName.MatchString(r.Slug) {
			continue
		}
		out = append(out, iconEntry{ID: id, Kind: "bangboo", URL: zzzdleBase + "icons/" + r.Slug + ".webp", Names: []string{r.Name}})
	}
	return out, nil
}

func fetchEndfieldCatalog(ctx context.Context, get func(context.Context, string) ([]byte, error)) ([]iconEntry, error) {
	var out []iconEntry
	for _, mod := range []struct{ file, kind string }{{"characters", "char"}, {"weapons", "weapon"}} {
		body, err := get(ctx, arkMetaBase+"endfield/data/"+mod.file+".json")
		if err != nil {
			return nil, err
		}
		var rows []struct {
			ID     string            `json:"id"`
			Name   map[string]string `json:"name"`
			Rarity int               `json:"rarity"`
			Assets struct {
				Icon string `json:"icon"`
			} `json:"assets"`
		}
		if err := json.Unmarshal(body, &rows); err != nil {
			return nil, fmt.Errorf("終末地圖鑑格式不符：%w", err)
		}
		for _, r := range rows {
			if r.ID == "" || r.Assets.Icon == "" || r.Rarity < 4 {
				continue
			}
			e := iconEntry{ID: r.ID, Rarity: r.Rarity, Kind: mod.kind, URL: arkMetaBase + r.Assets.Icon}
			for _, lang := range []string{"zh-tw", "zh-cn", "en-us", "ja-jp"} {
				if n := r.Name[lang]; n != "" {
					e.Names = append(e.Names, n)
				}
			}
			out = append(out, e)
		}
	}
	return out, nil
}

func fetchHSRCatalog(ctx context.Context, get func(context.Context, string) ([]byte, error)) ([]iconEntry, error) {
	type row struct {
		ID     string `json:"id"`
		Name   string `json:"name"`
		Rarity int    `json:"rarity"`
		Icon   string `json:"icon"`
	}
	names := map[string][]string{}
	var out []iconEntry
	for _, lang := range []string{"cht", "en"} {
		for _, mod := range []struct{ file, kind string }{{"characters", "char"}, {"light_cones", "weapon"}} {
			body, err := get(ctx, starRailBase+"index_new/"+lang+"/"+mod.file+".json")
			if err != nil {
				return nil, err
			}
			var rows map[string]row
			if err := json.Unmarshal(body, &rows); err != nil {
				return nil, fmt.Errorf("星鐵圖鑑格式不符：%w", err)
			}
			for id, r := range rows {
				if r.ID == "" {
					r.ID = id
				}
				if r.Name != "" {
					names[r.ID] = append(names[r.ID], r.Name)
				}
				if lang != "cht" || r.Icon == "" || r.Rarity < 4 {
					continue
				}
				out = append(out, iconEntry{ID: r.ID, Rarity: r.Rarity, Kind: mod.kind, URL: starRailBase + r.Icon})
			}
		}
	}
	for i := range out {
		out[i].Names = names[out[i].ID]
	}
	return out, nil
}

func fetchZZZCatalog(ctx context.Context, get func(context.Context, string) ([]byte, error)) ([]iconEntry, error) {
	locBody, err := get(ctx, enkaStoreBase+"locs.json")
	if err != nil {
		return nil, err
	}
	var locs map[string]map[string]string
	if err := json.Unmarshal(locBody, &locs); err != nil {
		return nil, fmt.Errorf("絕區零文字表格式不符：%w", err)
	}
	loc := func(key string) []string {
		var n []string
		for _, lang := range []string{"zh-tw", "zh-cn", "en"} {
			if v := locs[lang][key]; v != "" {
				n = append(n, v)
			}
		}
		return n
	}
	var out []iconEntry
	body, err := get(ctx, enkaStoreBase+"avatars.json")
	if err != nil {
		return nil, err
	}
	var avatars map[string]struct {
		Name       string `json:"Name"`
		Rarity     int    `json:"Rarity"`
		CircleIcon string `json:"CircleIcon"`
		Image      string `json:"Image"`
	}
	if err := json.Unmarshal(body, &avatars); err != nil {
		return nil, fmt.Errorf("絕區零代理人表格式不符：%w", err)
	}
	for id, a := range avatars {
		img := a.CircleIcon
		if img == "" {
			img = a.Image
		}
		if img == "" {
			continue
		}
		// Enka 的 Rarity：4 = S、3 = A，與抽卡紀錄的 rank_type 相同
		out = append(out, iconEntry{ID: id, Rarity: a.Rarity, Kind: "char", URL: enkaUIBase + img, Names: loc(a.Name)})
	}
	body, err = get(ctx, enkaStoreBase+"weapons.json")
	if err != nil {
		return nil, err
	}
	var weapons map[string]struct {
		ItemName  string `json:"ItemName"`
		Rarity    int    `json:"Rarity"`
		ImagePath string `json:"ImagePath"`
	}
	if err := json.Unmarshal(body, &weapons); err != nil {
		return nil, fmt.Errorf("絕區零音擎表格式不符：%w", err)
	}
	for id, w := range weapons {
		if w.ImagePath == "" || w.Rarity < 3 {
			continue
		}
		out = append(out, iconEntry{ID: id, Rarity: w.Rarity, Kind: "weapon", URL: enkaUIBase + w.ImagePath, Names: loc(w.ItemName)})
	}
	// 邦布是另一個來源；失敗時不影響代理人與音擎（邦布照舊用替代圖）。
	if bb, err := fetchZZZBangboo(ctx, get); err == nil {
		out = append(out, bb...)
	}
	return out, nil
}

// ── 快取 ──

// iconIndex 是 cache/icons/<遊戲>/index.json 的內容。
type iconIndex struct {
	Game      string      `json:"game"`
	Source    string      `json:"source"`
	Home      string      `json:"home"`
	Note      string      `json:"note,omitempty"`
	UpdatedAt string      `json:"updatedAt"`
	Entries   []iconEntry `json:"entries"`
	Failed    int         `json:"failed"`
}

type iconJob struct {
	Running bool   `json:"running"`
	Done    int    `json:"done"`
	Total   int    `json:"total"`
	Failed  int    `json:"failed"`
	Error   string `json:"error,omitempty"`
}

type iconCache struct {
	dir    string
	client *http.Client
	mu     sync.Mutex
	jobs   map[string]*iconJob
}

func newIconCache(baseDir string) *iconCache {
	return &iconCache{dir: filepath.Join(baseDir, "cache", "icons"), jobs: map[string]*iconJob{},
		client: &http.Client{Timeout: 30 * time.Second}}
}

var safeName = regexp.MustCompile(`^[A-Za-z0-9_.-]{1,80}$`)

func (c *iconCache) gameDir(game string) (string, error) {
	if _, ok := iconSources[game]; !ok {
		return "", errors.New("此遊戲沒有圖片來源")
	}
	return filepath.Join(c.dir, game), nil
}

// get 下載公開資源：固定的 User-Agent，不帶 Cookie、Referer 或任何帳號資訊。
func (c *iconCache) get(ctx context.Context, url string) ([]byte, error) {
	req, err := http.NewRequestWithContext(ctx, "GET", url, nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("User-Agent", "gacha-stats-icon-cache/1.0")
	resp, err := c.client.Do(req)
	if err != nil {
		return nil, fmt.Errorf("下載失敗：%s", strings.SplitN(err.Error(), ":", 2)[0])
	}
	defer resp.Body.Close()
	if resp.StatusCode != 200 {
		return nil, fmt.Errorf("下載失敗（HTTP %d）", resp.StatusCode)
	}
	return io.ReadAll(io.LimitReader(resp.Body, 8<<20))
}

func (c *iconCache) loadIndex(game string) (*iconIndex, error) {
	dir, err := c.gameDir(game)
	if err != nil {
		return nil, err
	}
	b, err := os.ReadFile(filepath.Join(dir, "index.json"))
	if err != nil {
		return nil, err
	}
	var idx iconIndex
	if err := json.Unmarshal(b, &idx); err != nil {
		return nil, err
	}
	return &idx, nil
}

// status 回傳目前的快取與下載進度，供前端組對照表。
func (c *iconCache) status(game string) map[string]any {
	c.mu.Lock()
	job := c.jobs[game]
	var jobCopy *iconJob
	if job != nil {
		j := *job
		jobCopy = &j
	}
	c.mu.Unlock()
	out := map[string]any{"game": game, "job": jobCopy}
	src := iconSources[game]
	if src == nil {
		out["available"] = false
		out["note"] = "目前找不到這款遊戲的單一物品頭像公開來源，以替代圖顯示。"
		return out
	}
	out["available"] = true
	out["source"], out["home"], out["note"] = src.Name, src.Home, src.Note
	idx, err := c.loadIndex(game)
	if err != nil {
		out["cached"] = 0
		return out
	}
	byID, byName := map[string]string{}, map[string]string{}
	cached := 0
	for _, e := range idx.Entries {
		if e.File == "" {
			continue
		}
		cached++
		byID[e.ID] = e.File
		for _, n := range e.Names {
			byName[n] = e.File
		}
	}
	out["cached"], out["failed"], out["updatedAt"] = cached, idx.Failed, idx.UpdatedAt
	out["byId"], out["byName"] = byID, byName
	return out
}

// download 在背景下載整份圖鑑；已存在的檔案不重抓。
func (c *iconCache) download(game string) error {
	dir, err := c.gameDir(game)
	if err != nil {
		return err
	}
	c.mu.Lock()
	if j := c.jobs[game]; j != nil && j.Running {
		c.mu.Unlock()
		return errors.New("圖片正在下載中")
	}
	job := &iconJob{Running: true}
	c.jobs[game] = job
	c.mu.Unlock()
	go func() {
		err := c.run(game, dir, job)
		c.mu.Lock()
		job.Running = false
		if err != nil {
			job.Error = err.Error()
		}
		c.mu.Unlock()
	}()
	return nil
}

func (c *iconCache) run(game, dir string, job *iconJob) error {
	ctx, cancel := context.WithTimeout(context.Background(), 15*time.Minute)
	defer cancel()
	src := iconSources[game]
	entries, err := src.Fetch(ctx, c.get)
	if err != nil {
		return err
	}
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	c.mu.Lock()
	job.Total = len(entries)
	c.mu.Unlock()
	par := 4
	if src.Gap > 0 {
		par = 1
	}
	sem := make(chan struct{}, par)
	var wg sync.WaitGroup
	for i := range entries {
		wg.Add(1)
		sem <- struct{}{}
		go func(e *iconEntry) {
			defer wg.Done()
			defer func() { <-sem }()
			ok := c.fetchOne(ctx, dir, e, src.Gap)
			c.mu.Lock()
			job.Done++
			if !ok {
				job.Failed++
			}
			c.mu.Unlock()
		}(&entries[i])
	}
	wg.Wait()
	c.mu.Lock()
	failed := job.Failed
	c.mu.Unlock()
	idx := iconIndex{Game: game, Source: src.Name, Home: src.Home, Note: src.Note,
		UpdatedAt: time.Now().Format("2006-01-02 15:04"), Entries: entries, Failed: failed}
	b, err := json.MarshalIndent(idx, "", " ")
	if err != nil {
		return err
	}
	return writeFileAtomic(filepath.Join(dir, "index.json"), b)
}

func iconFileName(e *iconEntry) string {
	ext := strings.ToLower(filepath.Ext(strings.SplitN(e.URL, "?", 2)[0]))
	if ext != ".png" && ext != ".webp" && ext != ".jpg" && ext != ".gif" {
		ext = ".png"
	}
	name := e.Kind + "_" + e.ID + ext
	if !safeName.MatchString(name) {
		return ""
	}
	return name
}

func (c *iconCache) fetchOne(ctx context.Context, dir string, e *iconEntry, gap time.Duration) bool {
	name := iconFileName(e)
	if name == "" {
		return false
	}
	p := filepath.Join(dir, name)
	if st, err := os.Stat(p); err == nil && st.Size() > 0 {
		e.File = name
		return true
	}
	if gap > 0 {
		time.Sleep(gap)
	}
	b, err := c.get(ctx, e.URL)
	if err != nil || !looksLikeImage(b) {
		return false
	}
	if err := writeFileAtomic(p, b); err != nil {
		return false
	}
	e.File = name
	return true
}

func looksLikeImage(b []byte) bool {
	if len(b) < 12 {
		return false
	}
	ct := http.DetectContentType(b)
	return strings.HasPrefix(ct, "image/")
}

func writeFileAtomic(p string, b []byte) error {
	tmp := p + ".tmp"
	if err := os.WriteFile(tmp, b, 0o644); err != nil {
		return err
	}
	return os.Rename(tmp, p)
}

// serveIcon 提供快取中的圖片（只允許安全檔名，不需工作階段：圖片不含個人資料）。
func (c *iconCache) serveIcon(w http.ResponseWriter, r *http.Request) {
	game, name := r.PathValue("game"), r.PathValue("file")
	dir, err := c.gameDir(game)
	if err != nil || !safeName.MatchString(name) || name == "index.json" {
		http.NotFound(w, r)
		return
	}
	b, err := os.ReadFile(filepath.Join(dir, name))
	if err != nil || !looksLikeImage(b) {
		http.NotFound(w, r)
		return
	}
	w.Header().Set("Content-Type", http.DetectContentType(b))
	w.Header().Set("Cache-Control", "max-age=86400")
	w.Header().Set("X-Content-Type-Options", "nosniff")
	w.Write(b)
}
