package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
	"time"
)

const synthMeta = `[{"Business":2,"Id":2,"Banners":[
{"GachaType":2,"StartTime":"2025-01-01T00:00:00+08:00","EndTime":"2025-02-01T00:00:00+08:00","UpGolden":[100],"UpPurple":[],"Version":"1.0"},
{"GachaType":1,"StartTime":"2024-01-01T00:00:00+08:00","EndTime":"9999-12-31T23:59:59+08:00","UpGolden":[],"UpPurple":[]}]}]`

func synthResolver(t *testing.T) func(Record) UpInfo {
	t.Helper()
	p := filepath.Join(testDir(t), "LatestV2.json")
	if err := os.WriteFile(p, []byte(synthMeta), 0o644); err != nil {
		t.Fatal(err)
	}
	book := loadUpBook(p)
	return upResolverFor(2, func() upBook { return book })
}

// useResolver 暫時替絕區零掛上 resolver，測試結束還原。
func useResolver(t *testing.T, game string, res func(Record) UpInfo) {
	old := games[game].UpResolver
	games[game].UpResolver = res
	t.Cleanup(func() { games[game].UpResolver = old })
}

func msOf(s string) int64 {
	tm, err := time.Parse(time.RFC3339, s)
	if err != nil {
		panic(err)
	}
	return tm.UnixMilli()
}

func TestUpResolverBoundaries(t *testing.T) {
	res := synthResolver(t)
	mk := func(pt, item string, ms int64) Record { return Record{PoolType: pt, ItemID: item, TimeMs: ms} }
	cases := []struct {
		name  string
		r     Record
		known bool
		up    bool
		ver   string
	}{
		{"起點含", mk("2", "100", msOf("2025-01-01T00:00:00+08:00")), true, true, "1.0"},
		{"終點含", mk("2", "999", msOf("2025-02-01T00:00:00+08:00")), true, false, "1.0"},
		{"起點前", mk("2", "100", msOf("2025-01-01T00:00:00+08:00")-1), false, false, ""},
		{"終點後", mk("2", "100", msOf("2025-02-01T00:00:00+08:00")+1), false, false, ""},
		{"time_ms=0", mk("2", "100", 0), false, false, ""},
		{"查無類型", mk("9", "100", msOf("2025-01-10T00:00:00+08:00")), false, false, ""},
		{"常駐無版本", mk("1", "5", msOf("2025-01-10T00:00:00+08:00")), true, false, ""},
	}
	for _, c := range cases {
		got := res(c.r)
		if got.Known != c.known || got.Up != c.up || got.Version != c.ver {
			t.Errorf("%s：得到 %+v", c.name, got)
		}
	}
	if !res(mk("2", "", 0)).HasUp || res(mk("1", "", 0)).HasUp {
		t.Error("hasUp 判定錯誤")
	}
}

func TestMetadataFallbackToSnapshot(t *testing.T) {
	bad := filepath.Join(testDir(t), "bad.json")
	os.WriteFile(bad, []byte("{not json"), 0o644)
	for _, p := range []string{bad, filepath.Join(testDir(t), "none.json"), ""} {
		book := loadUpBook(p)
		if len(book[2]) == 0 || len(book[1]) == 0 {
			t.Errorf("路徑 %q 未退回內嵌快照", p)
		}
	}
	// 時間格式錯誤也視為解析失敗
	badTime := filepath.Join(testDir(t), "bt.json")
	os.WriteFile(badTime, []byte(`[{"Business":2,"Banners":[{"GachaType":1,"StartTime":"x","EndTime":"y"}]}]`), 0o644)
	if len(loadUpBook(badTime)[2]) < 10 {
		t.Error("壞時間未退回快照")
	}
}

// 手算：金級 A(UP, 第 10 抽)、X(非 UP, 第 31 抽)、A(UP, 再 20 抽)、A(UP, 1 抽)
// upCount=3、upAvg=(10+51+1)/3=20.67、upWinCount=2（第一金、上一金為 UP）、
// upWinRate=2/(4-3+2)*100=66.67
func TestUpStatsHandComputed(t *testing.T) {
	useResolver(t, gameZZZ, synthResolver(t))

	ms := msOf("2025-01-10T00:00:00+08:00")
	var recs []Record
	add := func(filler int, item string) {
		for i := 0; i < filler; i++ {
			recs = append(recs, Record{Game: gameZZZ, PoolType: "2", Tier: 1, ItemID: "1", TimeMs: ms})
		}
		recs = append(recs, Record{Game: gameZZZ, PoolType: "2", Tier: 3, ItemID: item, ItemName: item, TimeMs: ms})
	}
	add(9, "100")
	add(30, "200")
	add(19, "100")
	add(0, "100")
	// 時間未知的金級：不算歪、up 為 nil
	recs = append(recs, Record{Game: gameZZZ, PoolType: "2", Tier: 3, ItemID: "100", ItemName: "u"})

	ps := computeStats(recs)[0]
	if !ps.HasUp || ps.UpCount != 3 || ps.UpAvg != 20.67 || ps.UpWinCount != 2 {
		t.Fatalf("得到 %+v", ps)
	}
	// 5 個金級（含未知）：2/(5-3+2)*100 = 50
	if ps.UpWinRate != 50 {
		t.Fatalf("upWinRate %v", ps.UpWinRate)
	}
	last := ps.SixList[len(ps.SixList)-1]
	if last.Up != nil || last.Version != "" {
		t.Fatalf("未知金級 %+v", last)
	}
	if u := ps.SixList[1].Up; u == nil || *u || ps.SixList[1].Version != "1.0" {
		t.Fatalf("歪的金級 %+v", ps.SixList[1])
	}

	// 去掉未知那筆：4 個金級 → 66.67
	ps = computeStats(recs[:len(recs)-1])[0]
	if ps.UpWinRate != 66.67 {
		t.Fatalf("upWinRate %v", ps.UpWinRate)
	}
}

func TestStandardPoolHasNoUpFields(t *testing.T) {
	useResolver(t, gameZZZ, synthResolver(t))
	ms := msOf("2025-01-10T00:00:00+08:00")
	ps := computeStats([]Record{{Game: gameZZZ, PoolType: "1", Tier: 3, ItemID: "5", TimeMs: ms}})[0]
	if ps.HasUp || ps.UpCount != 0 || ps.UpWinRate != 0 {
		t.Fatalf("%+v", ps)
	}
	b, _ := json.Marshal(ps)
	var m map[string]any
	json.Unmarshal(b, &m)
	for _, k := range []string{"hasUp", "upCount", "upAvg", "upWinRate", "upWinCount"} {
		if _, ok := m[k]; ok {
			t.Errorf("常駐池不應輸出 %s", k)
		}
	}
}

// 卡池 ID 不在 UP 名單內時，金級不輸出 up 欄位，只計入 upUnknown。
func TestEndfieldUnknownPoolHasNoUp(t *testing.T) {
	recs := []Record{
		{Game: gameEndfield, Category: "special", PoolType: "E_CharacterGachaPoolType_Special", PoolID: "special_9_9_9", Tier: 3, ItemID: "chr_x", TimeMs: 1},
		{Game: gameEndfield, Category: "special", PoolType: "E_CharacterGachaPoolType_Special", PoolID: "special_9_9_9", Tier: 1, ItemID: "2"},
	}
	b, _ := json.Marshal(computeStats(recs))
	var arr []map[string]any
	json.Unmarshal(b, &arr)
	if arr[0]["hasUp"] != true || arr[0]["upUnknown"] != float64(1) {
		t.Fatalf("%v", arr[0])
	}
	for _, k := range []string{"upCount", "upWinCount", "upWinRate", "upTrials"} {
		if _, ok := arr[0][k]; ok {
			t.Errorf("未知卡池輸出了 %s", k)
		}
	}
	six := arr[0]["sixList"].([]any)[0].(map[string]any)
	if _, ok := six["up"]; ok {
		t.Error("未知卡池的金級輸出了 up")
	}
}

// realUpStats 以 importHoyoDB 匯入真實資料複本（先複製到暫存），回傳兩款遊戲各類型的統計。
// metaPath 為空字串表示使用內嵌快照。
func realUpStats(t *testing.T, metaPath string) (map[string]PoolStats, map[string]PoolStats) {
	fx := os.Getenv("GACHA_FIXTURES")
	if fx == "" {
		t.Skip("未設定 GACHA_FIXTURES")
	}
	hp := filepath.Join(testDir(t), "HoYo.Gacha.v1.db")
	copyFile(t, filepath.Join(fx, "real", "HoYo.Gacha.v1.db"), hp)
	st := newTestStore(t)
	if _, err := st.importHoyoDB(hp); err != nil {
		t.Fatal(err)
	}
	book := loadUpBook(metaPath)
	useResolver(t, gameZZZ, upResolverFor(2, func() upBook { return book }))
	useResolver(t, gameHSR, upResolverFor(1, func() upBook { return book }))
	get := func(game string) map[string]PoolStats {
		var id int64
		if err := st.db.QueryRow(`SELECT id FROM accounts WHERE game=?`, game).Scan(&id); err != nil {
			t.Fatal(err)
		}
		recs, err := st.pulls(id, "")
		if err != nil {
			t.Fatal(err)
		}
		out := map[string]PoolStats{}
		for _, p := range computeStats(recs) {
			out[p.PoolType] = p
			t.Logf("%s 類型 %s 金級 %d UP %d upAvg %v upWin %d upWinRate %v hasUp %v",
				game, p.PoolType, p.Six, p.UpCount, p.UpAvg, p.UpWinCount, p.UpWinRate, p.HasUp)
		}
		return out
	}
	return get(gameZZZ), get(gameHSR)
}

func checkRealUp(t *testing.T, zzz, hsr map[string]PoolStats, withHSR bool) {
	type w struct{ six, up int }
	for k, want := range map[string]w{"2": {31, 21}, "3": {10, 7}, "1": {7, 0}, "5": {22, 0}} {
		if zzz[k].Six != want.six || zzz[k].UpCount != want.up {
			t.Errorf("絕區零 %s：金級 %d UP %d，預期 %v", k, zzz[k].Six, zzz[k].UpCount, want)
		}
	}
	if zzz["1"].HasUp || zzz["5"].HasUp || !zzz["2"].HasUp || !zzz["3"].HasUp {
		t.Error("絕區零 hasUp 錯誤")
	}
	if !withHSR {
		return
	}
	for k, want := range map[string]w{"11": {21, 16}, "12": {6, 4}, "1": {6, 0}, "21": {4, 2}, "22": {2, 1}} {
		if hsr[k].Six != want.six || hsr[k].UpCount != want.up {
			t.Errorf("星鐵 %s：金級 %d UP %d，預期 %v", k, hsr[k].Six, hsr[k].UpCount, want)
		}
	}
}

func TestRealUpCounts(t *testing.T) {
	fx := os.Getenv("GACHA_FIXTURES")
	if fx == "" {
		t.Skip("未設定 GACHA_FIXTURES")
	}
	meta := filepath.Join(testDir(t), "LatestV2.json")
	copyFile(t, filepath.Join(fx, "real", "GachaMetadata", "LatestV2.json"), meta)
	z, h := realUpStats(t, meta)
	checkRealUp(t, z, h, true)
}

func TestRealUpCountsSnapshot(t *testing.T) {
	z, h := realUpStats(t, "")
	checkRealUp(t, z, h, true)
}
