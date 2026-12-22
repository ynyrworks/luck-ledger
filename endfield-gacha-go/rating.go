package main

// 運氣評價：把玩家「每次出金所用抽數」與官方機率推得的理論分布比較。
//
// 基準來源：查不到可信的公開玩家統計（各遊戲的全球統計網站多為動態頁或無日期），
// 因此一律用官方公布的基礎機率、保底與綜合機率建立理論模型，畫面標示「理論值」。
// 模型：第 k 抽出金機率 p_k = base（k < softStart），之後每抽加 step，第 hard 抽必出。
// 若官方只公布綜合機率而未公布遞增幅度，step 由綜合機率反推（calibrated = true）。
//
// 只用已完成的出金間隔（上一次出金到這一次），目前尚未出金的抽數不算進平均。

import (
	"fmt"
	"math"
	"sort"
	"sync"
)

// pityModel 描述一種卡池的出金機率模型。
type pityModel struct {
	Base      float64 // 未進入遞增前的單抽機率
	SoftStart int     // 第幾抽開始遞增（含）；0 表示不遞增
	Step      float64 // 每抽增加的機率
	Hard      int     // 第幾抽必出
	// Consolidated 為官方公布的綜合機率（含保底）；Calibrate 時以它反推 Step。
	Consolidated float64
	Calibrate    bool
	Target       string // 評價對象，例如「出金」「當期限定五星」
	Source       string // 機率來源
	SourceDate   string // 來源日期
	Note         string // 模型假設說明

	once sync.Once
	pmf  []float64 // pmf[k-1] = 恰在第 k 抽出金的機率
}

// hazard 回傳第 k 抽（1 起算）在前面都沒出的條件下出金的機率。
func (m *pityModel) hazard(k int, step float64) float64 {
	if k >= m.Hard {
		return 1
	}
	p := m.Base
	if m.SoftStart > 0 && k >= m.SoftStart {
		p += float64(k-m.SoftStart+1) * step
	}
	return math.Min(1, math.Max(0, p))
}

func (m *pityModel) pmfWith(step float64) []float64 {
	out := make([]float64, m.Hard)
	surv := 1.0
	for k := 1; k <= m.Hard; k++ {
		h := m.hazard(k, step)
		out[k-1] = surv * h
		surv *= 1 - h
	}
	return out
}

func meanOf(pmf []float64) float64 {
	e := 0.0
	for i, p := range pmf {
		e += float64(i+1) * p
	}
	return e
}

// PMF 回傳（必要時先校準）的機率分布。
func (m *pityModel) PMF() []float64 {
	m.once.Do(func() {
		if m.Calibrate && m.Consolidated > 0 && m.SoftStart > 0 {
			target := 1 / m.Consolidated
			lo, hi := 0.0, 1.0
			for i := 0; i < 100; i++ { // 期望值隨 step 遞減，二分搜尋
				mid := (lo + hi) / 2
				if meanOf(m.pmfWith(mid)) > target {
					lo = mid
				} else {
					hi = mid
				}
			}
			m.Step = (lo + hi) / 2
		}
		m.pmf = m.pmfWith(m.Step)
	})
	return m.pmf
}

// Expected 回傳理論期望抽數。
func (m *pityModel) Expected() float64 { return meanOf(m.PMF()) }

// winModel 為「歪／不歪」的官方機率。
type winModel struct {
	P          float64 // 小保底時抽中 UP 的機率
	Source     string
	SourceDate string
}

const (
	srcHoYoHSR  = "崩壞：星穹鐵道遊戲內躍遷詳情公示（基礎機率、保底、綜合機率）"
	srcHoYoZZZ  = "絕區零遊戲內調頻詳情公示（基礎機率、保底、綜合機率）"
	srcEndfield = "GameWith 攻略整理之遊戲內機率（gamewith.net/akendfield/72373），非官方公示原文"
	srcSilver   = "白銀之城官方公告「後續優化內容及卡池機率」（silverpalace.elementagames.com/zh-tw/newsDetail?id=375，經 PTT C_Chat 轉載核對）"
	noteHoYo    = "官方未公布遞增方式：假設自第 %d 抽起線性遞增，幅度由官方綜合機率 %.2f%% 反推。"
)

func hoyoModel(base float64, soft, hard int, cons float64, src string) *pityModel {
	return &pityModel{Base: base, SoftStart: soft, Hard: hard, Consolidated: cons, Calibrate: true,
		Target: "出金", Source: src, SourceDate: "長期公示",
		Note: fmt.Sprintf(noteHoYo, soft, cons*100)}
}

// pityModels 以「遊戲|native_type」為鍵。查不到的卡池不評價。
var pityModels = map[string]*pityModel{}
var winModels = map[string]winModel{}

func init() {
	ef := func() *pityModel {
		return &pityModel{Base: 0.008, SoftStart: 66, Step: 0.05, Hard: 80, Target: "6★",
			Source: srcEndfield, SourceDate: "2026-01-30",
			Note: "基礎 0.8%，第 65 抽後每抽 +5%，第 80 抽必出 6★。"}
	}
	for _, nt := range []string{"E_CharacterGachaPoolType_Special", "E_CharacterGachaPoolType_Rerun",
		"E_CharacterGachaPoolType_Joint", "E_CharacterGachaPoolType_Standard"} {
		pityModels[gameEndfield+"|"+nt] = ef()
	}
	for _, nt := range []string{"weapon_special", "weapon_rerun", "weapon_constant"} {
		pityModels[gameEndfield+"|"+nt] = &pityModel{Base: 0.04, Hard: 40, Target: "6★ 武器",
			Source: srcEndfield, SourceDate: "2026-01-30",
			Note: "單件 6★ 機率 4%，4 次申領（40 件）內必出；以單件近似，未模擬十件一組。"}
	}

	// 星穹鐵道：角色 0.6%／90 抽／綜合 1.6%；光錐 0.8%／80 抽／綜合 1.87%。
	for _, nt := range []string{"11", "21", "1"} {
		pityModels[gameHSR+"|"+nt] = hoyoModel(0.006, 74, 90, 0.016, srcHoYoHSR)
	}
	for _, nt := range []string{"12", "22"} {
		pityModels[gameHSR+"|"+nt] = hoyoModel(0.008, 66, 80, 0.0187, srcHoYoHSR)
	}
	// 終末地特許尋訪：6★ 中 UP 占 50%，每個 6★ 都是獨立的 50/50。其他卡池沒有可信的 UP 機率，只列比例。
	winModels[gameEndfield+"|E_CharacterGachaPoolType_Special"] = winModel{0.5, srcEndfield, "2026-01-30"}

	winModels[gameHSR+"|11"] = winModel{0.5, srcHoYoHSR, "長期公示"}
	winModels[gameHSR+"|21"] = winModel{0.5, srcHoYoHSR, "長期公示"}
	winModels[gameHSR+"|12"] = winModel{0.75, srcHoYoHSR, "長期公示"}
	winModels[gameHSR+"|22"] = winModel{0.75, srcHoYoHSR, "長期公示"}

	// 絕區零：代理人 0.6%／90／1.6%；音擎 1%／80／2.0%；邦布 1%／80／2.0%。
	for _, nt := range []string{"2", "1"} {
		pityModels[gameZZZ+"|"+nt] = hoyoModel(0.006, 74, 90, 0.016, srcHoYoZZZ)
	}
	for _, nt := range []string{"3", "5"} {
		pityModels[gameZZZ+"|"+nt] = hoyoModel(0.01, 66, 80, 0.02, srcHoYoZZZ)
	}
	winModels[gameZZZ+"|2"] = winModel{0.5, srcHoYoZZZ, "長期公示"}
	winModels[gameZZZ+"|3"] = winModel{0.75, srcHoYoZZZ, "長期公示"}

	// 白銀之城：官方公布基礎、遞增終點與保底，遞增幅度由兩點直接算出，不需反推。
	sp := func(base, at float64, atPull, hard int, target, note string) *pityModel {
		return &pityModel{Base: base, SoftStart: 66, Step: (at - base) / float64(atPull-65), Hard: hard,
			Target: target, Source: srcSilver, SourceDate: "2026-12-19", Note: note}
	}
	pityModels[gameSilver+"|limited"] = sp(0.004, 0.30, 99, 100, "當期限定五星",
		"限定五星基礎 0.4%，第 66 抽起逐抽提升，第 99 抽達 30%，100 抽必得（官方綜合 1.4%）。官方未公布逐抽數值，本模型以線性內插，算得綜合約 1.49%，略高於官方值。只計兩次限定五星之間的完整間隔。")
	pityModels[gameSilver+"|motive"] = sp(0.004, 0.144, 79, 80, "當期限定五星動機",
		"限定五星動機基礎 0.4%，第 66 抽起逐抽提升，第 79 抽達 14.4%，80 抽必得（官方綜合 1.5%）。只計兩次限定之間的完整間隔。")
	for _, nt := range []string{"standard", "smotive"} {
		pityModels[gameSilver+"|"+nt] = sp(0.008, 0.358, 79, 80, "五星",
			"五星基礎 0.8%，第 66 抽起逐抽提升，第 79 抽達 35.8%，80 抽必得（官方綜合 1.8%）。")
	}
}

func modelFor(game, nativeType string) *pityModel { return pityModels[game+"|"+nativeType] }

// MinSamples 以下顯示「樣本不足」。
const MinSamples = 3

// Grade 為運氣等級，Key 供前端配色。
type Grade struct {
	Key   string `json:"key"`
	Label string `json:"label"`
}

// gradeOf 依運氣百分位（越高越歐）給等級。
func gradeOf(luck float64) Grade {
	switch {
	case luck >= 95:
		return Grade{"g7", "歐皇"}
	case luck >= 80:
		return Grade{"g6", "歐洲人"}
	case luck >= 60:
		return Grade{"g5", "小歐"}
	case luck >= 40:
		return Grade{"g4", "平均水準"}
	case luck >= 20:
		return Grade{"g3", "小非"}
	case luck >= 5:
		return Grade{"g2", "非洲人"}
	default:
		return Grade{"g1", "非酋"}
	}
}

// Rating 為單一卡池的評價。
type Rating struct {
	Target       string    `json:"target"`
	Samples      int       `json:"samples"`
	Mean         float64   `json:"mean"`
	Expected     float64   `json:"expected"`
	SoftStart    int       `json:"softStart,omitempty"` // 機率開始提升的抽數
	Luck         float64   `json:"luck"` // 0–100：理論上平均抽數比你多（更非）的比例
	Grade        *Grade    `json:"grade,omitempty"`
	Insufficient bool      `json:"insufficient"`
	Comment      string    `json:"comment"`
	Basis        string    `json:"basis"` // 一律「理論值」
	Source       string    `json:"source"`
	SourceDate   string    `json:"sourceDate"`
	Note         string    `json:"note"`
	Intervals    []int     `json:"intervals"`
	PMF          []float64 `json:"pmf"`
	Win          *WinRate  `json:"win,omitempty"`
}

// WinRate 為歪／不歪的統計與評價。
type WinRate struct {
	Wins         int     `json:"wins"`
	Trials       int     `json:"trials"`
	P            float64 `json:"p"` // 官方 UP 機率；0 表示無理論值、只顯示比例
	Luck         float64 `json:"luck"`
	Grade        *Grade  `json:"grade,omitempty"`
	Insufficient bool    `json:"insufficient"`
	Comment      string  `json:"comment"`
	Source       string  `json:"source,omitempty"`
	Label        string  `json:"label"` // 「不歪」或「限定」
}

// sumDist 回傳 n 次獨立抽樣總和的分布（index 為總和）。
func sumDist(pmf []float64, n int) []float64 {
	dist := []float64{1}
	for i := 0; i < n; i++ {
		next := make([]float64, len(dist)+len(pmf))
		for s, ps := range dist {
			if ps == 0 {
				continue
			}
			for k, pk := range pmf {
				next[s+k+1] += ps * pk
			}
		}
		dist = next
	}
	return dist
}

const exactLimit = 60 // 樣本數超過時改用常態近似

// luckPercentile 回傳理論玩家中「n 次總抽數比 sum 多」的比例（相等算一半），0–100。
func luckPercentile(pmf []float64, n, sum int) float64 {
	if n <= 0 {
		return 0
	}
	if n <= exactLimit {
		dist := sumDist(pmf, n)
		worse := 0.0
		for s := sum + 1; s < len(dist); s++ {
			worse += dist[s]
		}
		if sum >= 0 && sum < len(dist) {
			worse += dist[sum] / 2
		}
		return clamp100(worse * 100)
	}
	mu := meanOf(pmf)
	v := 0.0
	for i, p := range pmf {
		d := float64(i+1) - mu
		v += d * d * p
	}
	z := (float64(sum) - float64(n)*mu) / math.Sqrt(float64(n)*v)
	return clamp100((1 - normCDF(z)) * 100)
}

func normCDF(z float64) float64 { return 0.5 * math.Erfc(-z/math.Sqrt2) }

func clamp100(x float64) float64 { return math.Max(0, math.Min(100, x)) }

// binomLuck 回傳 n 次中贏 w 次在理論上的百分位：贏得比你少的比例（相等算一半）。
func binomLuck(w, n int, p float64) float64 {
	less, eq := 0.0, 0.0
	for k := 0; k <= n; k++ {
		pk := math.Exp(lchoose(n, k) + float64(k)*math.Log(p) + float64(n-k)*math.Log1p(-p))
		if k < w {
			less += pk
		} else if k == w {
			eq = pk
		}
	}
	return clamp100((less + eq/2) * 100)
}

func lchoose(n, k int) float64 {
	a, _ := math.Lgamma(float64(n + 1))
	b, _ := math.Lgamma(float64(k + 1))
	c, _ := math.Lgamma(float64(n - k + 1))
	return a - b - c
}

// rateIntervals 依理論模型評價一組完整出金間隔。
func rateIntervals(m *pityModel, intervals []int) *Rating {
	pmf := m.PMF()
	r := &Rating{Target: m.Target, Samples: len(intervals), Expected: round2(m.Expected()), SoftStart: m.SoftStart,
		Basis: "理論值", Source: m.Source, SourceDate: m.SourceDate, Note: m.Note,
		Intervals: append([]int{}, intervals...), PMF: pmf}
	if m.Calibrate {
		r.Note = fmt.Sprintf("%s（反推後每抽 +%.2f%%）", m.Note, m.Step*100)
	}
	sum := 0
	for _, v := range intervals {
		sum += v
	}
	if len(intervals) > 0 {
		r.Mean = round2(float64(sum) / float64(len(intervals)))
	}
	if len(intervals) < MinSamples {
		r.Insufficient = true
		r.Comment = fmt.Sprintf("樣本不足：只有 %d 次完整的%s間隔，至少需要 %d 次才評價。", len(intervals), m.Target, MinSamples)
		return r
	}
	r.Luck = round2(luckPercentile(pmf, len(intervals), sum))
	g := gradeOf(r.Luck)
	r.Grade = &g
	r.Comment = fmt.Sprintf("平均 %.1f 抽出一次%s（理論期望 %.1f 抽），運氣勝過約 %.0f%% 的理論抽卡者。",
		r.Mean, m.Target, r.Expected, r.Luck)
	return r
}

// rateWins 評價歪／不歪。
func rateWins(wm winModel, wins, trials int) *WinRate {
	w := &WinRate{Wins: wins, Trials: trials, P: wm.P, Source: wm.Source, Label: "不歪"}
	if trials < MinSamples {
		w.Insufficient = true
		w.Comment = fmt.Sprintf("樣本不足：只有 %d 次可判定的小保底。", trials)
		return w
	}
	w.Luck = round2(binomLuck(wins, trials, wm.P))
	g := gradeOf(w.Luck)
	w.Grade = &g
	w.Comment = fmt.Sprintf("小保底 %d 次中 %d 次抽中 UP（%.0f%%，理論 %.0f%%）。", trials, wins,
		float64(wins)/float64(trials)*100, wm.P*100)
	return w
}

// completedIntervals 從統計結果取出已完成的出金間隔（免費抽出的不算，未出金的當前抽數不算）。
func completedIntervals(ps *PoolStats) []int {
	out := []int{}
	for _, s := range ps.SixList {
		if !s.IsFree && s.Pity > 0 {
			out = append(out, s.Pity)
		}
	}
	return out
}

// hoyoWins 計算可判定的小保底次數：第一金或上一金為 UP 時，這一金是小保底；UP 未知時中斷判定。
func hoyoWins(list []SixStar) (wins, trials int) {
	state := 1 // 1 = 下一金為小保底，0 = 大保底，-1 = 未知
	for _, s := range list {
		if s.Up == nil {
			state = -1
			continue
		}
		if state == 1 {
			trials++
			if *s.Up {
				wins++
			}
		}
		if *s.Up {
			state = 1
		} else {
			state = 0
		}
	}
	return
}

// attachRatings 為每個卡池加上評價；silverIntervals 提供白銀之城限時池的限定間隔。
func attachRatings(stats []PoolStats, silver map[string]silverFeatured) {
	for i := range stats {
		ps := &stats[i]
		m := modelFor(ps.game, ps.PoolType)
		if m == nil {
			continue
		}
		if ps.game == gameSilver && ps.FeaturedLimit > 0 {
			sf := silver[ps.PoolType]
			ps.Rating = rateIntervals(m, sf.Intervals)
			if sf.Featured+sf.Off > 0 {
				w := &WinRate{Wins: sf.Featured, Trials: sf.Featured + sf.Off, Label: "限定",
					Comment: fmt.Sprintf("已標示的五星中，限定 %d 次、非限定 %d 次。官方沒有固定的歪率（限定機率會遞增），僅列比例、不評等。", sf.Featured, sf.Off)}
				if w.Trials < MinSamples {
					w.Insufficient = true
				}
				ps.Rating.Win = w
			}
			continue
		}
		ps.Rating = rateIntervals(m, completedIntervals(ps))
		wm, hasModel := winModels[ps.game+"|"+ps.PoolType]
		switch {
		case !ps.HasUp:
		case gameOf(ps.game) != nil && gameOf(ps.game).UpIndependent:
			ps.Rating.Win = independentWins(wm, hasModel, ps)
		case hasModel:
			w, n := hoyoWins(ps.SixList)
			ps.Rating.Win = rateWins(wm, w, n)
		}
	}
}

// independentWins 評價每個金都是獨立 50/50 的卡池（終末地）。沒有官方 UP 機率的卡池只列比例。
func independentWins(wm winModel, hasModel bool, ps *PoolStats) *WinRate {
	if ps.UpTrials == 0 && ps.UpUnknown == 0 {
		return nil
	}
	var w *WinRate
	if hasModel {
		w = rateWins(wm, ps.UpWinCount, ps.UpTrials)
		if !w.Insufficient {
			w.Comment = fmt.Sprintf("%d 個 6★ 中 %d 個是 UP（%.0f%%，理論 %.0f%%）。", ps.UpTrials, ps.UpWinCount,
				float64(ps.UpWinCount)/float64(ps.UpTrials)*100, wm.P*100)
		} else {
			w.Comment = fmt.Sprintf("樣本不足：只有 %d 個可判定的 6★。", ps.UpTrials)
		}
	} else {
		w = &WinRate{Wins: ps.UpWinCount, Trials: ps.UpTrials, Label: "不歪", Insufficient: ps.UpTrials < MinSamples,
			Comment: fmt.Sprintf("可判定的 6★ 中 UP %d 個、非 UP %d 個。找不到可信的 UP 機率，只列比例、不評等。", ps.UpWinCount, ps.UpTrials-ps.UpWinCount)}
	}
	w.Comment += " 免費抽出的 6★ 與單一卡池第 120 抽保證的 UP 不計入。"
	if ps.UpUnknown > 0 {
		w.Comment += fmt.Sprintf(" 另有 %d 個 6★ 的卡池不在 UP 名單（%s），標示未知、不計入。", ps.UpUnknown, theEndfieldBook().Source)
	}
	return w
}

// silverFeatured 為白銀之城限時池的限定五星統計。
type silverFeatured struct {
	Intervals []int // 兩次明確限定五星之間的完整間隔
	Featured  int
	Off       int
}

// silverFeaturedStats 依時間由舊到新的紀錄計算各限時池的限定間隔。
// 第一個限定之前的抽數不知道起點，不計；未標示的五星會中斷間隔。
func silverFeaturedStats(recs []Record) map[string]silverFeatured {
	out := map[string]silverFeatured{}
	since := map[string]int{} // -1 表示目前沒有可靠起點
	for _, r := range recs {
		if r.Game != gameSilver || r.Gift {
			continue
		}
		g := gameOf(r.Game)
		if g == nil || g.FeaturedLimits[r.PoolType] == 0 {
			continue
		}
		cur, ok := since[r.PoolType]
		if !ok {
			cur = -1
		}
		if cur >= 0 {
			cur++
		}
		sf := out[r.PoolType]
		if r.Tier == 3 {
			switch r.ItemType {
			case "f":
				sf.Featured++
				if cur > 0 {
					sf.Intervals = append(sf.Intervals, cur)
				}
				cur = 0
			case "o":
				sf.Off++
			default:
				cur = -1
			}
		}
		since[r.PoolType] = cur
		out[r.PoolType] = sf
	}
	return out
}

// sortedKeys 供測試穩定輸出。
func sortedKeys(m map[string]*pityModel) []string {
	out := make([]string, 0, len(m))
	for k := range m {
		out = append(out, k)
	}
	sort.Strings(out)
	return out
}
