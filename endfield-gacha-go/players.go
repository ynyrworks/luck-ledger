package main

// 公開抽卡追蹤網站的玩家統計（自願上傳者的樣本），照網頁上寫的數字原樣記錄，不推估。
// 每筆都附網址、查詢日期與樣本數；網頁沒寫的欄位留空（0）。

// PlayerAvg 為一個網站對某類卡池公開的玩家統計。
type PlayerAvg struct {
	Site     string  `json:"site"`               // 網站名稱
	URL      string  `json:"url"`                // 查詢的頁面
	Date     string  `json:"date"`               // 查詢日期
	DataDate string  `json:"dataDate,omitempty"` // 網頁標示的資料擷取日期（快照才有）
	Scope    string  `json:"scope"`              // 涵蓋範圍
	Players  int     `json:"players,omitempty"`  // 樣本玩家數；0 表示網頁只給範圍（見 PlayersText）
	PlayersText string `json:"playersText,omitempty"`
	Pulls    int     `json:"pulls,omitempty"`   // 樣本抽數
	AvgPity  float64 `json:"avgPity,omitempty"` // 平均出金抽數
	Rate     float64 `json:"rate,omitempty"`    // 出金率（%）
	WinRate  float64 `json:"winRate,omitempty"` // 不歪率／限定率（%）
	WinText  string  `json:"winText,omitempty"` // 不歪率只有範圍時的文字
	Note     string  `json:"note,omitempty"`
}

const (
	playersQueried = "2026-12-22"
	urlSRS         = "https://starrailstation.com/en/warp#global"
	urlEFB         = "https://www.enfieldbuild.com/pull-stats"
	urlEFP         = "https://endfieldplus.com/tracker/overall"
	urlSPT         = "https://silverpalacetools.com/tracker/overall"
	noteSilverNew  = "遊戲 2026-12-14 才上線，紀錄期間很短，還沒出五星的抽數多半沒算進平均，數字會偏低。"
)

// playerStats 以「遊戲|native_type」為鍵。
var playerStats = map[string][]PlayerAvg{
	// 星穹鐵道：Star Rail Station 全球統計。活動躍遷只提供每一期，沒有歷來合計，因此只列最新一期。
	gameHSR + "|1": {{Site: "Star Rail Station", URL: urlSRS, Date: playersQueried, Scope: "群星躍遷歷來合計",
		Players: 1180710, Pulls: 290496645, Rate: 1.77}},
	gameHSR + "|11": {{Site: "Star Rail Station", URL: urlSRS, Date: playersQueried, Scope: "僅最新一期角色活動躍遷（Indelible Coterie: Jing Yuan）",
		Players: 503, Pulls: 27059, Rate: 1.75, WinRate: 55.83, Note: "網站沒有活動躍遷的歷來合計；這一期樣本少。"}},
	gameHSR + "|12": {{Site: "Star Rail Station", URL: urlSRS, Date: playersQueried, Scope: "僅最新一期光錐活動躍遷（Coalesced Truths: Before Dawn）",
		Players: 306, Pulls: 10718, Rate: 2.07, WinRate: 73.96, Note: "網站沒有活動躍遷的歷來合計；這一期樣本少。"}},
	gameHSR + "|21": {{Site: "Star Rail Station", URL: urlSRS, Date: playersQueried, Scope: "聯動角色躍遷（Of the Beginning, Enuma Elish）",
		Players: 8486, Pulls: 746056, Rate: 1.67, WinRate: 57.58}},
	gameHSR + "|22": {{Site: "Star Rail Station", URL: urlSRS, Date: playersQueried, Scope: "聯動光錐躍遷（Age of Gods Golden Gate）",
		Players: 3162, Pulls: 105124, Rate: 2.09, WinRate: 79.59}},

	// 終末地：enfieldbuild 轉載的 EndfieldPlus 快照（2026-10-20），以及 EndfieldPlus 即時頁的當期卡池。
	gameEndfield + "|E_CharacterGachaPoolType_Special": {
		{Site: "enfieldbuild（EndfieldPlus 快照）", URL: urlEFB, Date: playersQueried, DataDate: "2026-10-20",
			Scope: "13 期特許尋訪，依各期樣本加權，不含免費抽", PlayersText: "各期 418–9,229 人", Pulls: 5918374, AvgPity: 47.0,
			WinText: "各期 56.33%–60.43%", Note: "網頁沒有不歪率的合計；範圍不含來源自己標錯 UP 的 2 期（Yvonne、Gilberta 首期）。"},
		{Site: "EndfieldPlus", URL: urlEFP, Date: playersQueried, Scope: "僅當期卡池（Kay）",
			Players: 1870, Pulls: 119757, AvgPity: 46, WinRate: 53.18},
	},
	gameEndfield + "|E_CharacterGachaPoolType_Joint": {{Site: "enfieldbuild（EndfieldPlus 快照）", URL: urlEFB, Date: playersQueried, DataDate: "2026-10-20",
		Scope: "Festival Headhunting", Players: 9130, Pulls: 299068, Rate: 1.29, Note: "網頁沒有這個卡池的平均抽數與不歪率。"}},
	gameEndfield + "|E_CharacterGachaPoolType_Standard": {{Site: "enfieldbuild（EndfieldPlus 快照）", URL: urlEFB, Date: playersQueried, DataDate: "2026-10-20",
		Scope: "Basic Headhunting", Players: 13398, Pulls: 1206502, Rate: 1.75, Note: "網頁沒有這個卡池的平均抽數。"}},
	gameEndfield + "|E_CharacterGachaPoolType_Beginner": {{Site: "enfieldbuild（EndfieldPlus 快照）", URL: urlEFB, Date: playersQueried, DataDate: "2026-10-20",
		Scope: "New Horizons Headhunting", Players: 5225, Pulls: 203940, Rate: 2.70, Note: "網頁沒有這個卡池的平均抽數。"}},
	gameEndfield + "|weapon_special": {{Site: "enfieldbuild（EndfieldPlus 快照）", URL: urlEFB, Date: playersQueried, DataDate: "2026-10-20",
		Scope: "所有武器卡池合計（All Weapons）", Players: 13321, Pulls: 3130050, Rate: 5.19, AvgPity: 17.6, WinRate: 29.38}},
	gameEndfield + "|weapon_rerun": {{Site: "enfieldbuild（EndfieldPlus 快照）", URL: urlEFB, Date: playersQueried, DataDate: "2026-10-20",
		Scope: "所有武器卡池合計（All Weapons）", Players: 13321, Pulls: 3130050, Rate: 5.19, AvgPity: 17.6, WinRate: 29.38}},
	gameEndfield + "|weapon_constant": {{Site: "enfieldbuild（EndfieldPlus 快照）", URL: urlEFB, Date: playersQueried, DataDate: "2026-10-20",
		Scope: "Basic Weapon", Players: 7150, Pulls: 252670, Rate: 4.91, AvgPity: 14.4, WinRate: 32.21}},

	// 白銀之城：SilverPalaceTools 全服統計。平均五星抽數是任意五星，不是限定五星。
	gameSilver + "|limited": {{Site: "SilverPalaceTools", URL: urlSPT, Date: playersQueried, Scope: "所有限時劇目",
		Players: 1236, Pulls: 92887, AvgPity: 43.3, Rate: 2.0, WinRate: 75.6, Note: noteSilverNew}},
	gameSilver + "|motive": {{Site: "SilverPalaceTools", URL: urlSPT, Date: playersQueried, Scope: "所有限時獨白",
		Players: 1151, Pulls: 49810, AvgPity: 40.1, Rate: 1.8, WinRate: 74.7, Note: noteSilverNew}},
	gameSilver + "|standard": {{Site: "SilverPalaceTools", URL: urlSPT, Date: playersQueried, Scope: "固定劇目",
		Players: 1255, Pulls: 52557, AvgPity: 32.1, Rate: 1.4, Note: noteSilverNew}},
	gameSilver + "|smotive": {{Site: "SilverPalaceTools", URL: urlSPT, Date: playersQueried, Scope: "固定獨白",
		Players: 366, Pulls: 8825, AvgPity: 29.2, Rate: 1.3, Note: noteSilverNew}},
	gameSilver + "|debut": {{Site: "SilverPalaceTools", URL: urlSPT, Date: playersQueried, Scope: "首演",
		Players: 1203, Pulls: 56610, AvgPity: 37.1, Rate: 2.3, Note: noteSilverNew}},
}

// playersNone 為查不到玩家統計時要顯示的說明（以遊戲為鍵）。
var playersNone = map[string]string{
	gameZZZ: "查不到公開的全服統計（" + playersQueried + " 查詢）：zzz.rng.moe 只顯示個人匯入的統計；" +
		"signaltracker.gg 的全服統計頁被 robots.txt 禁止自動讀取，因此沒有讀取；stardb.gg 只有個人統計。只用理論值比較。",
	gameHSR: "Star Rail Station 只公開各期與群星躍遷的統計；這個卡池沒有對應的數字，只用理論值比較。",
	gameEndfield: "enfieldbuild／EndfieldPlus 沒有這個卡池的統計，只用理論值比較。",
	gameSilver:   "SilverPalaceTools 沒有這個卡池的統計，只用理論值比較。",
}

// attachPlayers 為每個卡池附上公開的玩家統計，沒有就附上說明。
func attachPlayers(stats []PoolStats) {
	for i := range stats {
		ps := &stats[i]
		if p, ok := playerStats[ps.game+"|"+ps.PoolType]; ok {
			ps.Players = p
		} else {
			ps.PlayersNote = playersNone[ps.game]
		}
	}
}
