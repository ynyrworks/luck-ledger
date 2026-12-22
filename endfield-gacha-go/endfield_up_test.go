package main

import (
	"strings"
	"testing"
)

func efRec(pool, poolID, item string, tier int, free bool) Record {
	return Record{Game: gameEndfield, Category: "special", PoolType: pool, PoolID: poolID, ItemID: item, Tier: tier, IsFree: free, TimeMs: 1}
}

func TestEndfieldBookEmbedded(t *testing.T) {
	b := theEndfieldBook()
	if b.Pools["special_1_0_1"] != "chr_0016_laevat" || b.Pools["weponbox_1_0_1"] != "wpn_sword_0006" {
		t.Fatalf("快照內容不符：%v", b.Pools)
	}
	if _, ok := b.Pools["standard"]; ok {
		t.Error("基礎尋訪沒有 UP，不應列入")
	}
	if b.Source == "" || b.Date == "" {
		t.Error("快照缺少來源或日期")
	}
}

func TestEndfieldUpResolver(t *testing.T) {
	sp := "E_CharacterGachaPoolType_Special"
	if i := endfieldUpResolver(efRec(sp, "special_1_0_1", "chr_0016_laevat", 3, false)); !i.Known || !i.Up || !i.HasUp {
		t.Errorf("UP 判定錯誤：%+v", i)
	}
	if i := endfieldUpResolver(efRec(sp, "special_1_0_1", "chr_0005_chen", 3, false)); !i.Known || i.Up {
		t.Errorf("歪判定錯誤：%+v", i)
	}
	if i := endfieldUpResolver(efRec(sp, "special_9_9_9", "chr_0016_laevat", 3, false)); i.Known || !i.HasUp {
		t.Errorf("未知卡池應為未知：%+v", i)
	}
	if i := endfieldUpResolver(efRec("E_CharacterGachaPoolType_Standard", "standard", "chr_0005_chen", 3, false)); i.HasUp || i.Known {
		t.Errorf("基礎尋訪不應有 UP：%+v", i)
	}
}

// 每個 6★ 都是獨立 50/50：歪了之後下一個不會自動算贏；免費、未知卡池、120 抽保證的 UP 都不計入。
func TestEndfieldIndependentWins(t *testing.T) {
	sp := "E_CharacterGachaPoolType_Special"
	var recs []Record
	add := func(n int, poolID string) {
		for i := 0; i < n; i++ {
			recs = append(recs, efRec(sp, poolID, "x", 1, false))
		}
	}
	add(10, "special_1_0_1")
	recs = append(recs, efRec(sp, "special_1_0_1", "chr_0005_chen", 3, false)) // 歪
	add(10, "special_1_0_1")
	recs = append(recs, efRec(sp, "special_1_0_1", "chr_0006_wolfgd", 3, false)) // 又歪（沒有大保底）
	add(10, "special_1_0_1")
	recs = append(recs, efRec(sp, "special_1_0_1", "chr_0016_laevat", 3, false)) // UP
	recs = append(recs, efRec(sp, "special_1_0_1", "chr_0016_laevat", 3, true))  // 免費 UP：不計
	add(5, "special_9_9_9")
	recs = append(recs, efRec(sp, "special_9_9_9", "chr_0016_laevat", 3, false)) // 未知卡池
	// 新卡池墊到第 120 抽才出 UP：保證的，不計
	add(119, "special_1_0_2")
	recs = append(recs, efRec(sp, "special_1_0_2", "chr_0017_yvonne", 3, false))
	recs = append(recs, efRec(sp, "special_1_0_2", "chr_0017_yvonne", 3, false)) // 同卡池之後的 UP 正常計入

	ps := computeStats(recs)[0]
	if !ps.HasUp || ps.UpTrials != 4 || ps.UpWinCount != 2 || ps.UpUnknown != 1 || ps.UpWinRate != 50 {
		t.Fatalf("trials=%d wins=%d unknown=%d rate=%v", ps.UpTrials, ps.UpWinCount, ps.UpUnknown, ps.UpWinRate)
	}
	if ps.SixList[4].Up != nil {
		t.Error("未知卡池的 6★ 不應有 up")
	}
	stats := []PoolStats{ps}
	attachRatings(stats, nil)
	w := stats[0].Rating.Win
	if w == nil || w.P != 0.5 || w.Trials != 4 || w.Wins != 2 || w.Grade == nil {
		t.Fatalf("win=%+v", w)
	}
	if !strings.Contains(w.Comment, "1 個 6★ 的卡池不在 UP 名單") {
		t.Errorf("評語沒有說明未知卡池：%s", w.Comment)
	}
}

// 武器池沒有可信的 UP 機率：只列比例。
func TestEndfieldWeaponWinIsRatioOnly(t *testing.T) {
	var recs []Record
	for i := 0; i < 4; i++ {
		recs = append(recs, efRec("weapon_special", "weponbox_1_0_1", "wpn_sword_0006", 3, false))
	}
	stats := computeStats(recs)
	attachRatings(stats, nil)
	w := stats[0].Rating.Win
	if w == nil || w.P != 0 || w.Grade != nil || w.Wins != 4 || w.Trials != 4 {
		t.Fatalf("win=%+v", w)
	}
}

func TestAttachPlayers(t *testing.T) {
	stats := []PoolStats{
		{PoolType: "E_CharacterGachaPoolType_Special", game: gameEndfield},
		{PoolType: "2", game: gameZZZ},
		{PoolType: "limited", game: gameSilver},
	}
	attachPlayers(stats)
	if len(stats[0].Players) != 2 || stats[0].Players[0].AvgPity != 47.0 {
		t.Errorf("終末地：%+v", stats[0].Players)
	}
	if stats[1].Players != nil || !strings.Contains(stats[1].PlayersNote, "rng.moe") {
		t.Errorf("絕區零應只有說明：%+v", stats[1])
	}
	if p := stats[2].Players; len(p) != 1 || p[0].Players != 1236 || !strings.Contains(p[0].Note, "偏低") {
		t.Errorf("白銀之城：%+v", p)
	}
	// 每筆都要有網址、查詢日期、範圍與樣本數。
	for k, list := range playerStats {
		for _, p := range list {
			if p.URL == "" || p.Date == "" || p.Scope == "" || (p.Players == 0 && p.PlayersText == "") {
				t.Errorf("%s 缺少出處或樣本數：%+v", k, p)
			}
		}
	}
}
