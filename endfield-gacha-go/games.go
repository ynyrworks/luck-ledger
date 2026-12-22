package main

// 遊戲登記表：每款遊戲的卡池類別、星級對應與保底上限都登記在這裡。
// 統計（stats.go）只看 tier 與這張表，新增遊戲只需在 games 加一筆，不必改統計程式。
//
// 通用 tier：3 = 金、2 = 紫、1 = 藍。

import (
	"sort"
	"strings"
)

// CategoryInfo 描述一個 native_type（原生卡池類型）。
type CategoryInfo struct {
	Category string // 通用類別：special / standard / weapon …（寫入 records.category）
	Name     string // 顯示名稱
	Order    int    // 顯示順序，小的在前
	PityMax  int    // 金保底上限
	Shared   bool   // 同一 native_type 內的各卡池是否共享保底（目前統計一律依 native_type 分組）
}

// TierInfo 為原始星級對應到的通用 tier 與顯示文字。
type TierInfo struct {
	Tier  int    // 3 金、2 紫、1 藍
	Label string // 6★、S、5★ …
}

// Game 為單一遊戲的登記項。
type Game struct {
	ID         string
	Name       string
	Categories map[string]CategoryInfo // 以 native_type 為鍵
	Tiers      map[int]TierInfo        // 以原始星級（rank_raw）為鍵
	Source     string                  // 資料來源識別：endfield-account、hoyo-native（快取同步 + 匯入）
	CanSync    bool                    // 是否有同步功能
	// UpResolver 判定金級是否為 UP 與所屬版本，可為 nil（nil 時統計不輸出 UP 欄位）。
	UpResolver func(r Record) UpInfo
	// UpIndependent 為 true 時每個金都是獨立的 50/50（沒有歪了之後的大保底），例如終末地。
	UpIndependent bool
	// DefaultPity 為不認得的 native_type 的金保底上限。
	DefaultPity int
	// 限定五星保底與任意五星的出貨間隔分開計算。
	FeaturedLimits map[string]int
	// FallbackPity 可選：對不認得的 native_type 提供更精確的保底（nil 則用 DefaultPity）。
	FallbackPity func(nativeType string) int
}

const (
	gameSilver = "silverpalace"
	gameZZZ    = "zzz"
	gameHSR    = "hsr"
)

// games 為登記表，鍵為 accounts.game。
var games = map[string]*Game{}

// registerGame 登記一款遊戲。
func registerGame(g *Game) { games[g.ID] = g }

func init() {
	// 沿用 Silver Palace Pity 的匯出鍵。官方限時池公告見 README。
	registerGame(&Game{
		ID: gameSilver, Name: "白銀之城", Source: "silver-import",
		Tiers: map[int]TierInfo{5: {3, "5★"}, 4: {2, "4★"}, 3: {1, "3★"}, 0: {0, "3★ 或 4★"}},
		Categories: map[string]CategoryInfo{
			"limited":  {"special", "限時劇目", 0, 0, true},
			"motive":   {"weapon", "限時獨白", 1, 0, true},
			"standard": {"standard", "固定劇目", 2, 80, false}, // 官方公告 id=375：80 抽內必得五星
			"smotive":  {"weapon", "固定獨白", 3, 80, false},
			"debut":    {"beginner", "首演", 4, 0, false},
		},
		FeaturedLimits: map[string]int{"limited": 100, "motive": 80},
	})
	registerGame(&Game{
		ID: gameEndfield, Name: "明日方舟：終末地", Source: "endfield-account", CanSync: true,
		Tiers: map[int]TierInfo{6: {3, "6★"}, 5: {2, "5★"}, 4: {1, "4★"}},
		Categories: map[string]CategoryInfo{
			"E_CharacterGachaPoolType_Special":  {"special", "特許尋訪", 0, 80, true},
			"E_CharacterGachaPoolType_Rerun":    {"rerun", "重構尋訪", 1, 80, true},
			"E_CharacterGachaPoolType_Joint":    {"joint", "輝光慶典", 2, 80, true},
			"E_CharacterGachaPoolType_Standard": {"standard", "基礎尋訪", 3, 80, true},
			// 啟程池 40 抽：來源是 GameWith 等攻略；endfield.gg 寫 50，舊 Tauri 程式也寫 50。
			// 使用者已決定用 40，待遊戲內公示確認。
			"E_CharacterGachaPoolType_Beginner": {"beginner", "啟程尋訪", 4, 40, true},
			"weapon_special":                    {"weapon", "限定申領", 5, 40, true},
			"weapon_rerun":                      {"weapon", "重構申領", 6, 40, true},
			"weapon_constant":                   {"weapon", "常駐申領", 7, 40, true},
		},
		DefaultPity:   80,
		UpResolver:    endfieldUpResolver,
		UpIndependent: true,
		FallbackPity: func(nt string) int {
			if strings.HasPrefix(nt, "weapon") {
				return 40
			}
			return 80
		},
	})
	registerGame(&Game{
		ID: gameZZZ, Name: "絕區零", Source: "hoyo-native", CanSync: true,
		Tiers: map[int]TierInfo{4: {3, "S"}, 3: {2, "A"}, 2: {1, "B"}},
		Categories: map[string]CategoryInfo{
			"2": {"special", "獨家頻段", 0, 90, true},
			"3": {"weapon", "音擎頻段", 1, 80, true},
			"1": {"standard", "常駐頻段", 2, 90, true},
			"5": {"bangboo", "邦布頻段", 3, 80, true},
		},
		DefaultPity: 90,
		UpResolver:  upResolverFor(2, theUpBook),
	})
	registerGame(&Game{
		ID: gameHSR, Name: "崩壞：星穹鐵道", Source: "hoyo-native", CanSync: true,
		Tiers: map[int]TierInfo{5: {3, "5★"}, 4: {2, "4★"}, 3: {1, "3★"}},
		Categories: map[string]CategoryInfo{
			"11": {"special", "角色活動躍遷", 0, 90, true},
			"12": {"weapon", "光錐活動躍遷", 1, 80, true},
			"21": {"special_collab", "聯動角色活動躍遷", 2, 90, true},
			"22": {"weapon", "聯動光錐活動躍遷", 3, 80, true},
			"1":  {"standard", "群星躍遷", 4, 90, true},
		},
		DefaultPity: 90,
		UpResolver:  upResolverFor(1, theUpBook),
	})
}

// gameOf 以 accounts.game 查登記項；空字串視為終末地（舊資料），查不到回傳 nil。
func gameOf(id string) *Game {
	if id == "" {
		id = gameEndfield
	}
	return games[id]
}

// category 查 native_type 的登記資訊；ok 為 false 表示不認得。
func (g *Game) category(nativeType string) (CategoryInfo, bool) {
	if g == nil {
		return CategoryInfo{}, false
	}
	c, ok := g.Categories[nativeType]
	return c, ok
}

// tierOfRank 把原始星級換成通用 tier；不認得回傳 0。
func (g *Game) tierOfRank(rank int) int {
	if g == nil {
		return 0
	}
	return g.Tiers[rank].Tier
}

// poolTypeName 回傳 native_type 的顯示名稱；不認得就用原字串。
func poolTypeName(game, nativeType string) string {
	if c, ok := gameOf(game).category(nativeType); ok {
		return c.Name
	}
	return nativeType
}

// pityMaxFor 回傳金保底上限；不認得的 native_type 用該遊戲預設值。
func pityMaxFor(game, nativeType string) int {
	g := gameOf(game)
	if c, ok := g.category(nativeType); ok {
		return c.PityMax
	}
	if g == nil {
		return 80
	}
	if g.FallbackPity != nil {
		return g.FallbackPity(nativeType)
	}
	return g.DefaultPity
}

// categoryOrder 回傳顯示順序；不認得的排在最後。
func categoryOrder(game, nativeType string) int {
	if c, ok := gameOf(game).category(nativeType); ok {
		return c.Order
	}
	return 1 << 20
}

// gameIDs 回傳已登記遊戲 ID（排序後），供測試與介面使用。
func gameIDs() []string {
	out := make([]string, 0, len(games))
	for id := range games {
		out = append(out, id)
	}
	sort.Strings(out)
	return out
}

// upResolver 回傳 UpResolver；g 為 nil 時回傳 nil。
func (g *Game) upResolver() func(r Record) UpInfo {
	if g == nil {
		return nil
	}
	return g.UpResolver
}

// 以下為 /api/games 回傳的介面資訊。

type categoryView struct {
	NativeType string `json:"nativeType"`
	Name       string `json:"name"`
	Kind       string `json:"kind"` // char / weapon，與統計的 kind 一致
	PityMax    int    `json:"pityMax"`
}

type tierView struct {
	Tier  int    `json:"tier"` // 3 金、2 紫、1 藍
	Rank  int    `json:"rank"` // 原始星級（紀錄的 rarity）
	Label string `json:"label"`
}

type gameView struct {
	ID         string         `json:"id"`
	Name       string         `json:"name"`
	CanSync    bool           `json:"canSync"`
	Categories []categoryView `json:"categories"`
	Tiers      []tierView     `json:"tiers"`
}

// gameViews 回傳介面用的遊戲清單：遊戲依終末地、絕區零、星鐵（其他再依 ID），類別依登記表顯示順序，tier 由金到藍。
func gameViews() []gameView {
	ids := []string{gameEndfield, gameZZZ, gameHSR}
	seen := map[string]bool{}
	for _, id := range ids {
		seen[id] = true
	}
	for _, id := range gameIDs() {
		if !seen[id] {
			ids = append(ids, id)
		}
	}
	out := []gameView{}
	for _, id := range ids {
		g := games[id]
		if g == nil {
			continue
		}
		v := gameView{ID: g.ID, Name: g.Name, CanSync: g.CanSync,
			Categories: []categoryView{}, Tiers: []tierView{}}
		nts := make([]string, 0, len(g.Categories))
		for nt := range g.Categories {
			nts = append(nts, nt)
		}
		sort.Slice(nts, func(i, j int) bool {
			a, b := g.Categories[nts[i]], g.Categories[nts[j]]
			if a.Order != b.Order {
				return a.Order < b.Order
			}
			return nts[i] < nts[j]
		})
		for _, nt := range nts {
			c := g.Categories[nt]
			v.Categories = append(v.Categories, categoryView{nt, c.Name, kindOf(c.Category), c.PityMax})
		}
		for rank, t := range g.Tiers {
			v.Tiers = append(v.Tiers, tierView{t.Tier, rank, t.Label})
		}
		sort.Slice(v.Tiers, func(i, j int) bool { return v.Tiers[i].Tier > v.Tiers[j].Tier })
		out = append(out, v)
	}
	return out
}
