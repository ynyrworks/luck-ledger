package main

import (
	"database/sql"
	"os"
	"path/filepath"
	"strconv"
	"testing"
)

func TestGameRegistry(t *testing.T) {
	want := map[string]map[string]int{
		gameEndfield: {
			"E_CharacterGachaPoolType_Special": 80, "E_CharacterGachaPoolType_Rerun": 80,
			"E_CharacterGachaPoolType_Joint": 80, "E_CharacterGachaPoolType_Standard": 80,
			"E_CharacterGachaPoolType_Beginner": 40, // 啟程池使用者決定 40
			"weapon_special":                    40, "weapon_rerun": 40, "weapon_constant": 40,
		},
		gameZZZ: {"1": 90, "2": 90, "3": 80, "5": 80},
		gameHSR: {"1": 90, "11": 90, "21": 90, "12": 80, "22": 80},
	}
	for id, cats := range want {
		g := games[id]
		if g == nil {
			t.Fatalf("缺少遊戲 %s", id)
		}
		if len(g.Categories) != len(cats) {
			t.Errorf("%s 類別數 %d，預期 %d", id, len(g.Categories), len(cats))
		}
		for nt, pity := range cats {
			c, ok := g.Categories[nt]
			if !ok || c.PityMax != pity || c.Name == "" {
				t.Errorf("%s/%s = %+v，預期保底 %d", id, nt, c, pity)
			}
		}
	}
	if poolTypeName(gameEndfield, "weapon_special") != "限定申領" {
		t.Error("終末地名稱不符")
	}
	// 星級對應
	for _, c := range []struct {
		game string
		rank int
		tier int
		lbl  string
	}{
		{gameEndfield, 6, 3, "6★"}, {gameEndfield, 5, 2, "5★"}, {gameEndfield, 4, 1, "4★"},
		{gameZZZ, 4, 3, "S"}, {gameZZZ, 3, 2, "A"}, {gameZZZ, 2, 1, "B"},
		{gameHSR, 5, 3, "5★"}, {gameHSR, 4, 2, "4★"}, {gameHSR, 3, 1, "3★"},
	} {
		ti := games[c.game].Tiers[c.rank]
		if ti.Tier != c.tier || ti.Label != c.lbl {
			t.Errorf("%s rank %d = %+v", c.game, c.rank, ti)
		}
	}
}

func TestUnknownNativeType(t *testing.T) {
	recs := []Record{
		{Game: gameEndfield, Category: "weapon_x", PoolType: "weapon_new", Tier: 3},
		{Game: gameEndfield, Category: "x", PoolType: "brand_new", Tier: 3},
		{Game: gameZZZ, Category: "x", PoolType: "99", Tier: 3},
	}
	st := computeStats(recs)
	if len(st) != 3 {
		t.Fatalf("得 %d 組，預期 3（不可遺失）", len(st))
	}
	got := map[string]PoolStats{}
	for _, p := range st {
		got[p.PoolType] = p
	}
	if p := got["weapon_new"]; p.Name != "weapon_new" || p.PityMax != 40 || p.Six != 1 {
		t.Errorf("weapon_new: %+v", p)
	}
	if p := got["brand_new"]; p.PityMax != 80 {
		t.Errorf("brand_new: %+v", p)
	}
	if p := got["99"]; p.PityMax != 90 || p.Name != "99" {
		t.Errorf("zzz 99: %+v", p)
	}
	// 不認得的遊戲也不 panic
	computeStats([]Record{{Game: "nope", PoolType: "a", Tier: 3}})
}

// 只加登記項就能統計：假遊戲不需改 stats.go。
func TestFakeGameOnlyRegistry(t *testing.T) {
	registerGame(&Game{
		ID: "fake", Name: "假遊戲", Source: "test",
		Tiers:      map[int]TierInfo{9: {3, "SSR"}, 8: {2, "SR"}, 7: {1, "R"}},
		Categories: map[string]CategoryInfo{"a": {"special", "甲池", 0, 5, true}},
	})
	defer delete(games, "fake")
	var recs []Record
	for i, rank := range []int{7, 7, 9, 8, 7, 9, 7} {
		recs = append(recs, Record{Game: "fake", Category: "special", PoolType: "a", PoolID: "p",
			Rarity: rank, Tier: games["fake"].tierOfRank(rank), SeqID: strconv.Itoa(i)})
	}
	st := computeStats(recs)
	if len(st) != 1 {
		t.Fatalf("得 %d 組", len(st))
	}
	p := st[0]
	if p.Name != "甲池" || p.PityMax != 5 || p.Total != 7 || p.Six != 2 || p.Five != 1 || p.Four != 4 || p.Pity != 1 {
		t.Fatalf("%+v", p)
	}
	if len(p.SixList) != 2 || p.SixList[0].Pity != 3 || p.SixList[1].Pity != 3 {
		t.Fatalf("sixList %+v", p.SixList)
	}
}

// 以真實 HoYo.Gacha 資料庫驗證絕區零與星鐵的金級數量。
func TestRealHoYoStats(t *testing.T) {
	fx := os.Getenv("GACHA_FIXTURES")
	if fx == "" {
		t.Skip("未設定 GACHA_FIXTURES")
	}
	dst := filepath.Join(testDir(t), "HoYo.Gacha.v1.db")
	copyFile(t, filepath.Join(fx, "real", "HoYo.Gacha.v1.db"), dst)
	db, err := sql.Open("sqlite", "file:"+filepath.ToSlash(dst)+"?mode=ro")
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	rows, err := db.Query(`SELECT business, id, gacha_type, rank_type FROM HG_GACHA_RECORDS ORDER BY length(id), id`)
	if err != nil {
		t.Fatal(err)
	}
	byGame := map[string][]Record{}
	for rows.Next() {
		var biz, nt, rank int
		var id string
		if err := rows.Scan(&biz, &id, &nt, &rank); err != nil {
			rows.Close()
			t.Fatal(err)
		}
		game := map[int]string{1: gameHSR, 2: gameZZZ}[biz]
		if game == "" {
			continue
		}
		native := strconv.Itoa(nt)
		cat := ""
		if c, ok := games[game].category(native); ok {
			cat = c.Category
		}
		byGame[game] = append(byGame[game], Record{Game: game, Category: cat, PoolType: native, PoolID: native,
			SeqID: id, Rarity: rank, Tier: games[game].tierOfRank(rank)})
	}
	if err := rows.Err(); err != nil {
		t.Fatal(err)
	}
	rows.Close()

	check := func(game string, want map[string]int) {
		got := map[string]int{}
		for _, p := range computeStats(byGame[game]) {
			got[p.PoolType] = p.Six
			t.Logf("%s 類型 %s %s：共 %d 抽，金 %d，紫 %d，藍 %d，目前保底 %d/%d",
				game, p.PoolType, p.Name, p.Total, p.Six, p.Five, p.Four, p.Pity, p.PityMax)
		}
		for nt, w := range want {
			if got[nt] != w {
				t.Errorf("%s 類型 %s 金級 %d，預期 %d", game, nt, got[nt], w)
			}
		}
	}
	check(gameZZZ, map[string]int{"2": 31, "3": 10, "1": 7, "5": 22})
	check(gameHSR, map[string]int{"11": 21, "12": 6, "1": 6, "21": 4, "22": 2})
}
