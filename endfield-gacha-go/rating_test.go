package main

import (
	"math"
	"strconv"
	"testing"
)

func near(a, b, tol float64) bool { return math.Abs(a-b) <= tol }

func TestPityModelsSumToOneAndHardPity(t *testing.T) {
	for _, k := range sortedKeys(pityModels) {
		m := pityModels[k]
		pmf := m.PMF()
		if len(pmf) != m.Hard {
			t.Errorf("%s 長度 %d，應為 %d", k, len(pmf), m.Hard)
		}
		sum := 0.0
		for _, p := range pmf {
			if p < 0 {
				t.Errorf("%s 出現負機率", k)
			}
			sum += p
		}
		if !near(sum, 1, 1e-9) {
			t.Errorf("%s 機率總和 %v", k, sum)
		}
		if m.Expected() <= 1 || m.Expected() >= float64(m.Hard) {
			t.Errorf("%s 期望值 %v 不合理", k, m.Expected())
		}
	}
}

// 校準後的期望值必須等於官方綜合機率的倒數。
func TestHoYoCalibrationMatchesConsolidated(t *testing.T) {
	cases := map[string]float64{
		gameHSR + "|11": 1 / 0.016, gameHSR + "|12": 1 / 0.0187,
		gameZZZ + "|2": 1 / 0.016, gameZZZ + "|3": 1 / 0.02,
	}
	for k, want := range cases {
		if got := pityModels[k].Expected(); !near(got, want, 0.01) {
			t.Errorf("%s 期望 %.3f，應為 %.3f", k, got, want)
		}
	}
}

// 白銀之城用官方兩點直接建模，算出的綜合機率應與官方公布值相符（容許 0.05 個百分點）。
// 限時劇目線性內插得約 1.49%，官方寫 1.4%：官方未公布逐抽數值，說明文字已註明此出入，這裡放寬到 0.12 個百分點。
func TestSilverModelsReproduceOfficialConsolidated(t *testing.T) {
	cases := map[string]float64{"limited": 0.014, "motive": 0.015, "standard": 0.018, "smotive": 0.018}
	for nt, want := range cases {
		m := modelFor(gameSilver, nt)
		got := 1 / m.Expected()
		tol := 0.0005
		if nt == "limited" {
			tol = 0.0012
		}
		if !near(got, want, tol) {
			t.Errorf("%s 綜合機率 %.4f，官方 %.4f", nt, got, want)
		}
	}
	if h := modelFor(gameSilver, "limited").hazard(99, modelFor(gameSilver, "limited").Step); !near(h, 0.30, 1e-9) {
		t.Errorf("第 99 抽機率 %v", h)
	}
}

func TestEndfieldModelShape(t *testing.T) {
	m := modelFor(gameEndfield, "E_CharacterGachaPoolType_Special")
	if h := m.hazard(65, m.Step); !near(h, 0.008, 1e-12) {
		t.Errorf("第 65 抽 %v", h)
	}
	if h := m.hazard(66, m.Step); !near(h, 0.058, 1e-12) {
		t.Errorf("第 66 抽 %v", h)
	}
	if m.PMF()[79] <= 0 {
		t.Error("第 80 抽必出")
	}
	if modelFor(gameEndfield, "E_CharacterGachaPoolType_Beginner") != nil {
		t.Error("啟程池只有一次保底，不應評價")
	}
}

func TestLuckPercentileMonotonicAndBounds(t *testing.T) {
	pmf := modelFor(gameHSR, "11").PMF()
	prev := 101.0
	for sum := 5 * 10; sum <= 5*90; sum += 20 {
		l := luckPercentile(pmf, 5, sum)
		if l < 0 || l > 100 {
			t.Fatalf("超出範圍 %v", l)
		}
		if l > prev {
			t.Fatalf("總抽數越多應越非：sum=%d luck=%v prev=%v", sum, l, prev)
		}
		prev = l
	}
	if l := luckPercentile(pmf, 1, 90); l > 30 {
		t.Errorf("吃滿保底應偏非，得到 %v", l)
	}
}

// 常態近似與精確卷積在交界處要接近。
func TestLuckPercentileApproxContinuity(t *testing.T) {
	pmf := modelFor(gameZZZ, "3").PMF()
	m := meanOf(pmf)
	for _, off := range []float64{-200, 0, 200} {
		sumExact := int(m*float64(exactLimit) + off)
		sumApprox := int(m*float64(exactLimit+1) + off)
		a, b := luckPercentile(pmf, exactLimit, sumExact), luckPercentile(pmf, exactLimit+1, sumApprox)
		if !near(a, b, 4) {
			t.Errorf("off=%v 精確 %.2f 近似 %.2f", off, a, b)
		}
	}
}

func TestGradeBoundaries(t *testing.T) {
	cases := map[float64]string{100: "歐皇", 95: "歐皇", 94.9: "歐洲人", 80: "歐洲人", 60: "小歐", 50: "平均水準",
		40: "平均水準", 39.9: "小非", 20: "小非", 19: "非洲人", 5: "非洲人", 4.9: "非酋", 0: "非酋"}
	for l, want := range cases {
		if g := gradeOf(l); g.Label != want {
			t.Errorf("luck=%v 得 %s，應為 %s", l, g.Label, want)
		}
	}
}

func TestBinomLuck(t *testing.T) {
	if l := binomLuck(5, 10, 0.5); !near(l, 50, 1e-9) {
		t.Errorf("對稱時應為 50，得 %v", l)
	}
	if binomLuck(10, 10, 0.5) < 99 || binomLuck(0, 10, 0.5) > 1 {
		t.Error("全贏／全輸的百分位不正確")
	}
	if binomLuck(3, 4, 0.75) >= binomLuck(4, 4, 0.75) {
		t.Error("贏越多應越歐")
	}
}

func TestRateIntervalsInsufficientAndComment(t *testing.T) {
	m := modelFor(gameHSR, "11")
	r := rateIntervals(m, []int{70, 80})
	if !r.Insufficient || r.Grade != nil || r.Basis != "理論值" {
		t.Fatalf("兩次樣本應顯示樣本不足：%+v", r)
	}
	r = rateIntervals(m, []int{10, 12, 15, 20})
	if r.Insufficient || r.Grade == nil || r.Grade.Label != "歐皇" {
		t.Fatalf("四次都很早出金應為歐皇：%+v", r.Grade)
	}
	if r.Mean != 14.25 || r.Samples != 4 {
		t.Errorf("平均 %v 樣本 %d", r.Mean, r.Samples)
	}
}

// 目前尚未出金的抽數不算進評價的平均。
func TestRatingExcludesCurrentPity(t *testing.T) {
	var recs []Record
	seq := 0
	add := func(n int, goldAtEnd bool) {
		for i := 1; i <= n; i++ {
			seq++
			tier, rank := 1, 3
			if goldAtEnd && i == n {
				tier, rank = 3, 5
			}
			recs = append(recs, Record{Game: gameHSR, Category: "special", Kind: "char", PoolType: "11",
				SeqID: strconv.Itoa(seq), ItemName: "x", Tier: tier, Rarity: rank})
		}
	}
	add(50, true)
	add(70, true)
	add(60, true)
	add(85, false) // 目前墊了 85 抽
	stats := computeStats(recs)
	attachRatings(stats, nil)
	r := stats[0].Rating
	if r == nil || r.Samples != 3 || r.Mean != 60 {
		t.Fatalf("應只計三次完整間隔、平均 60：%+v", r)
	}
	if stats[0].Pity != 85 {
		t.Errorf("目前保底 %d", stats[0].Pity)
	}
}

// 各遊戲、各卡池分開算：同一帳號的角色池與光錐池用不同模型。
func TestRatingsSeparatedByPool(t *testing.T) {
	var recs []Record
	for i := 1; i <= 120; i++ {
		for _, pt := range []string{"11", "12"} {
			tier, rank := 1, 3
			if i%40 == 0 {
				tier, rank = 3, 5
			}
			recs = append(recs, Record{Game: gameHSR, Kind: kindOf(map[string]string{"11": "special", "12": "weapon"}[pt]),
				Category: map[string]string{"11": "special", "12": "weapon"}[pt], PoolType: pt,
				SeqID: strconv.Itoa(i), Tier: tier, Rarity: rank})
		}
	}
	stats := computeStats(recs)
	attachRatings(stats, nil)
	if len(stats) != 2 || stats[0].Rating == nil || stats[1].Rating == nil {
		t.Fatalf("兩個卡池都要有評價")
	}
	if stats[0].Rating.Expected == stats[1].Rating.Expected {
		t.Error("角色池與光錐池理論期望應不同")
	}
	if stats[0].Rating.Luck == stats[1].Rating.Luck {
		t.Error("同樣間隔在不同模型下百分位應不同")
	}
}

func TestHoyoWins(t *testing.T) {
	b := func(v bool) *bool { return &v }
	// 贏、輸（下一金大保底）、UP（大保底不算）、贏、未知（中斷）、UP（不知前一金，不算）、輸
	list := []SixStar{{Up: b(true)}, {Up: b(false)}, {Up: b(true)}, {Up: b(true)}, {Up: nil}, {Up: b(true)}, {Up: b(false)}}
	w, n := hoyoWins(list)
	if w != 2 || n != 4 {
		t.Errorf("得 %d/%d，應為 2/4", w, n)
	}
}

func TestSilverFeaturedStats(t *testing.T) {
	var recs []Record
	seq := 0
	add := func(n int, itemType string) {
		for i := 1; i <= n; i++ {
			seq++
			r := Record{Game: gameSilver, PoolType: "limited", SeqID: strconv.Itoa(seq), Tier: 0}
			if i == n && itemType != "-" {
				r.Tier, r.Rarity, r.ItemType = 3, 5, itemType
			}
			recs = append(recs, r)
		}
	}
	add(40, "f") // 起點未知，不計
	add(30, "o") // 非限定不重置
	add(20, "f") // 完整間隔 50
	add(10, "")  // 未標示五星中斷
	add(30, "f") // 起點不可靠，不計
	add(77, "f") // 完整間隔 77
	add(15, "-") // 目前墊 15，不計
	sf := silverFeaturedStats(recs)["limited"]
	if len(sf.Intervals) != 2 || sf.Intervals[0] != 50 || sf.Intervals[1] != 77 {
		t.Fatalf("間隔 %v", sf.Intervals)
	}
	if sf.Featured != 4 || sf.Off != 1 {
		t.Errorf("限定 %d 非限定 %d", sf.Featured, sf.Off)
	}
	stats := computeStats(recs)
	attachRatings(stats, silverFeaturedStats(recs))
	r := stats[0].Rating
	if r == nil || !r.Insufficient || r.Samples != 2 || r.Win == nil || r.Win.P != 0 || r.Win.Grade != nil {
		t.Fatalf("白銀限時池評價 %+v", r)
	}
}
