package main

import (
	"os"
	"path/filepath"
	"testing"
)

func TestDecodeTokenKeepsPlus(t *testing.T) {
	cases := map[string]string{
		"abc+def/ghi==":         "abc+def/ghi==",
		"abc%2Bdef%2Fghi%3D%3D": "abc+def/ghi==",
		"  abc+def  ":           "abc+def",
	}
	for in, want := range cases {
		if got := decodeToken(in); got != want {
			t.Errorf("decodeToken(%q) = %q, want %q", in, got, want)
		}
	}
}

func TestNormalizeAccountToken(t *testing.T) {
	cases := map[string]string{
		`{"code":0,"data":{"content":"TOK+1/="},"msg":""}`: "TOK+1/=",
		`{"status":0,"data":{"token":"T2"}}`:               "T2",
		`  "raw-token"  `:                                  "raw-token",
	}
	for in, want := range cases {
		if got := normalizeAccountToken(in); got != want {
			t.Errorf("normalizeAccountToken(%q) = %q, want %q", in, got, want)
		}
	}
}

func TestParseRecordFlexibleTypes(t *testing.T) {
	r := parseRecord("char", "E_CharacterGachaPoolType_Special",
		[]byte(`{"poolId":"special_1","charName":"A","rarity":"6","isFree":true,"gachaTs":1780732100228,"seqId":804,"kind":"gift_x"}`))
	if r.Rarity != 6 || !r.IsFree || r.GachaTs != "1780732100228" || r.SeqID != "804" || !r.Gift || r.ItemName != "A" {
		t.Fatalf("unexpected parse: %+v", r)
	}
	w := parseRecord("weapon", "", []byte(`{"poolId":"weaponbox_constant_2","weaponName":"W","rarity":6,"seqId":"1"}`))
	if w.PoolType != "weapon_constant" || w.ItemName != "W" {
		t.Fatalf("unexpected weapon parse: %+v", w)
	}
}

func TestStatsPity(t *testing.T) {
	pt := "E_CharacterGachaPoolType_Special"
	var recs []Record
	add := func(rarity int, free bool) {
		recs = append(recs, Record{Game: gameEndfield, Category: "special", Tier: tierOf(rarity), Kind: "char", PoolType: pt, PoolID: "p1", Rarity: rarity, IsFree: free})
	}
	for i := 0; i < 9; i++ {
		add(4, false)
	}
	add(6, false) // 第 10 抽出 6★
	add(6, true)  // 免費 6★：不重置、不計保底
	for i := 0; i < 3; i++ {
		add(4, false)
	}
	recs = append(recs, Record{Game: gameEndfield, Category: "special", Tier: 3, Kind: "char", PoolType: pt, Rarity: 6, Gift: true}) // 贈禮不計
	st := computeStats(recs)
	if len(st) != 1 {
		t.Fatalf("want 1 group, got %d", len(st))
	}
	p := st[0]
	if p.Total != 14 || p.Paid != 13 || p.Free != 1 || p.Six != 2 || p.Pity != 3 {
		t.Fatalf("unexpected stats: %+v", p)
	}
	if p.SixList[0].Pity != 10 || p.AvgSix != 10 {
		t.Fatalf("unexpected six list/avg: %+v avg=%v", p.SixList, p.AvgSix)
	}
}

// 用舊版 Tauri 資料庫（若存在）驗證匯入與去重。
func TestImportLegacy(t *testing.T) {
	legacy := filepath.Join("..", "endfield-gacha-tauri", "src-tauri", "target", "debug", "data", "endfield_gacha.db")
	if _, err := os.Stat(legacy); err != nil {
		t.Skip("沒有舊資料庫")
	}
	st, err := openStore(filepath.Join(testDir(t), "t.db"))
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { st.db.Close() })
	id, err := st.upsertAccount(Account{Provider: "gryphline", RoleID: "test", ServerID: "2"}, "")
	if err != nil {
		t.Fatal(err)
	}
	n, err := st.importLegacy(id, legacy)
	if err != nil || n == 0 {
		t.Fatalf("import: n=%d err=%v", n, err)
	}
	again, _ := st.importLegacy(id, legacy)
	if again != 0 {
		t.Fatalf("second import should add 0, got %d", again)
	}
	recs, _ := st.pulls(id, "char")
	for _, p := range computeStats(recs) {
		t.Logf("%s：%d 抽，6★ %d，目前墊 %d，平均 %.1f", p.Name, p.Total, p.Six, p.Pity, p.AvgSix)
	}
	t.Logf("匯入 %d 筆", n)
}
