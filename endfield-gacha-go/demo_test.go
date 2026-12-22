package main

// 示範資料：以理論模型模擬四款遊戲的假抽卡紀錄，寫進指定的新資料庫，供無頭截圖與手動檢查。
// 只在設定 DEMO_DB 時執行，不碰任何真實資料庫。DEMO_ICONS 可指向 cache/icons 以取用真實物品 ID 與名稱。
//
//	DEMO_DB=D:\tmp\demo.db DEMO_ICONS=D:\tmp\cache\icons go test -run TestMakeDemoDB

import (
	"encoding/json"
	"fmt"
	"math/rand/v2"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"testing"
	"time"
)

type demoCatalog map[int][]iconEntry // 依星級分組

func loadDemoCatalog(dir, game string, kind string) demoCatalog {
	out := demoCatalog{}
	if dir == "" {
		return out
	}
	b, err := os.ReadFile(filepath.Join(dir, game, "index.json"))
	if err != nil {
		return out
	}
	var idx iconIndex
	if json.Unmarshal(b, &idx) != nil {
		return out
	}
	for _, e := range idx.Entries {
		if e.Kind == kind {
			out[e.Rarity] = append(out[e.Rarity], e)
		}
	}
	return out
}

func (c demoCatalog) pick(rng *rand.Rand, rarity int, fallback string) (id, name string) {
	list := c[rarity]
	if len(list) == 0 {
		return "", fmt.Sprintf("%s%d", fallback, rng.IntN(20)+1)
	}
	e := list[rng.IntN(len(list))]
	name = e.ID
	if len(e.Names) > 0 {
		name = e.Names[0]
	}
	return e.ID, name
}

func (c demoCatalog) nameOf(id string) string {
	for _, l := range c {
		for _, e := range l {
			if e.ID == id && len(e.Names) > 0 {
				return e.Names[0]
			}
		}
	}
	return "ID " + id
}

// demoSim 依模型逐抽決定是否出金；紫色每 10 抽保底一次。
type demoSim struct {
	m          *pityModel
	pity, pity2 int
}

func (s *demoSim) next(rng *rand.Rand) int {
	s.m.PMF()
	s.pity++
	s.pity2++
	if rng.Float64() < s.m.hazard(s.pity, s.m.Step) {
		s.pity = 0
		return 3
	}
	if s.pity2 >= 10 || rng.Float64() < 0.051 {
		s.pity2 = 0
		return 2
	}
	return 1
}

func TestMakeDemoDB(t *testing.T) {
	path := os.Getenv("DEMO_DB")
	if path == "" {
		t.Skip("設定 DEMO_DB 才會產生示範資料")
	}
	icons := os.Getenv("DEMO_ICONS")
	st, err := openStore(path)
	if err != nil {
		t.Fatal(err)
	}
	defer st.db.Close()
	rng := rand.New(rand.NewPCG(20261222, 7))
	var rows []importRow
	seq := 0
	nextID := func() string { seq++; return fmt.Sprintf("%019d", 1700000000000000000+int64(seq)) }

	// ── 星鐵、絕區零：沿著真實卡池時間與 UP 名單模擬，才能顯示歪／不歪 ──
	type hoyo struct {
		game     string
		business int
		types    []string
		ranks    [3]int // 金、紫、藍的原始星級
		std      map[string][]string
	}
	for _, h := range []hoyo{
		{gameHSR, 1, []string{"11", "12", "1"}, [3]int{5, 4, 3}, map[string][]string{
			"11": {"1003", "1004", "1101", "1104", "1107", "1209", "1211"}, "1": {"1003", "1004", "1101", "1104", "1107", "1209", "1211"},
			"12": {"23000", "23002", "23003", "23004", "23005", "23012", "23013"}}},
		{gameZZZ, 2, []string{"2", "3", "1"}, [3]int{4, 3, 2}, map[string][]string{
			"2": {"1021", "1041", "1101", "1141", "1181", "1211"}, "1": {"1021", "1041", "1101", "1141", "1181", "1211"},
			"3": {"14102", "14110", "14114", "14104", "14118", "14121"}}},
	} {
		chars, weps := loadDemoCatalog(icons, h.game, "char"), loadDemoCatalog(icons, h.game, "weapon")
		book := theUpBook()[h.business]
		for _, nt := range h.types {
			cat := chars
			if c, _ := gameOf(h.game).category(nt); c.Category == "weapon" {
				cat = weps
			}
			sim := &demoSim{m: modelFor(h.game, nt)}
			guaranteed := false
			wm := winModels[h.game+"|"+nt]
			banners := book
			if nt == "1" {
				st := time.Date(2025, 1, 1, 12, 0, 0, 0, time.UTC).UnixMilli()
				banners = []upBanner{{GachaType: 1, Start: st, End: st + 300*864e5}}
			}
			for _, b := range banners {
				if strconv.Itoa(b.GachaType) != nt {
					continue
				}
				if nt != "1" && (b.Start < time.Date(2024, 6, 1, 0, 0, 0, 0, time.UTC).UnixMilli() || b.End > time.Now().UnixMilli()+90*864e5) {
					continue
				}
				pulls := 20 + rng.IntN(110)
				if nt == "1" {
					pulls = 260
				}
				span := b.End - b.Start
				for i := 0; i < pulls; i++ {
					ms := b.Start + int64(float64(span)*float64(i)/float64(pulls))
					tier := sim.next(rng)
					rank := h.ranks[3-tier]
					var id, name string
					switch {
					case tier == 3 && len(b.UpGolden) > 0 && nt != "1":
						if guaranteed || rng.Float64() < wm.P {
							id = strconv.FormatInt(b.UpGolden[0], 10)
							guaranteed = false
						} else {
							std := h.std[nt]
							id = std[rng.IntN(len(std))]
							guaranteed = true
						}
						name = cat.nameOf(id)
					case tier == 3:
						std := h.std[nt]
						id = std[rng.IntN(len(std))]
						name = cat.nameOf(id)
					default:
						id, name = cat.pick(rng, rank, "物品")
						if tier == 1 {
							id, name = "", "低星物品"
						}
					}
					tm := time.UnixMilli(ms).In(time.FixedZone("UTC+8", 8*3600))
					rows = append(rows, importRow{Game: h.game, UID: "demo-" + h.game, NativeType: nt, PoolID: strconv.Itoa(b.GachaType),
						RecordID: nextID(), ItemID: id, Name: name, Lang: "zh-tw", TimeRaw: tm.Format("2006-01-02 15:04:05"),
						TimeMs: ms, Rank: rank, Count: 1})
				}
			}
		}
	}

	// ── 終末地 ──
	efChars, efWeps := loadDemoCatalog(icons, gameEndfield, "char"), loadDemoCatalog(icons, gameEndfield, "weapon")
	start := time.Date(2026, 1, 22, 12, 0, 0, 0, time.Local)
	// 卡池 ID 依時間輪替，使用內嵌 UP 名單裡的真實卡池 ID；最後一段用名單外的 ID 示範「未知」。
	efPools := func(prefix string) []string {
		var ids []string
		for id := range theEndfieldBook().Pools {
			if strings.HasPrefix(id, prefix) {
				ids = append(ids, id)
			}
		}
		sort.Strings(ids)
		return append(ids, prefix+"9_9_9")
	}
	for _, p := range []struct {
		nt, pool string
		n        int
		cat      demoCatalog
		ranks    [3]int
		pools    []string
		upRate   float64
	}{
		{"E_CharacterGachaPoolType_Special", "特許尋訪・示範", 420, efChars, [3]int{6, 5, 4}, efPools("special_1_"), 0.5},
		{"E_CharacterGachaPoolType_Standard", "基礎尋訪", 150, efChars, [3]int{6, 5, 4}, []string{"standard"}, 0},
		{"weapon_special", "限定申領・示範", 160, efWeps, [3]int{6, 5, 4}, efPools("weponbox_1_"), 0.25},
	} {
		sim := &demoSim{m: modelFor(gameEndfield, p.nt)}
		for i := 0; i < p.n; i++ {
			ms := start.Add(time.Duration(i*330/p.n) * 24 * time.Hour).Add(time.Duration(rng.IntN(36000)) * time.Second).UnixMilli()
			poolID := p.pools[i*len(p.pools)/p.n]
			tier := sim.next(rng)
			id, name := p.cat.pick(rng, p.ranks[3-tier], "幹員")
			if tier == 3 && p.upRate > 0 && rng.Float64() < p.upRate {
				if up := theEndfieldBook().Pools[poolID]; up != "" {
					for _, e := range p.cat[6] {
						if e.ID == up && len(e.Names) > 0 {
							id, name = e.ID, e.Names[0]
						}
					}
				}
			}
			if tier == 1 {
				id, name = "", "4★ 示範"
			}
			rows = append(rows, importRow{Game: gameEndfield, UID: "demo-endfield", NativeType: p.nt, PoolID: poolID, RecordID: nextID(),
				ItemID: id, Name: name, TimeRaw: strconv.FormatInt(ms, 10), TimeMs: ms, Rank: p.ranks[3-tier], Count: 1})
		}
	}

	// ── 絕區零邦布頻段（邦布圖鑑沒有星級，S／A 隨機挑） ──
	bangboo := loadDemoCatalog(icons, gameZZZ, "bangboo")[0]
	bSim := &demoSim{m: modelFor(gameZZZ, "5")}
	bStart := time.Date(2025, 6, 1, 12, 0, 0, 0, time.Local)
	for i := 0; i < 160; i++ {
		ms := bStart.Add(time.Duration(i*500/160) * 24 * time.Hour).UnixMilli()
		tier := bSim.next(rng)
		r := importRow{Game: gameZZZ, UID: "demo-zzz", NativeType: "5", PoolID: "5", RecordID: nextID(),
			TimeRaw: strconv.FormatInt(ms, 10), TimeMs: ms, Rank: tier + 1, Count: 1, Name: "邦布示範"}
		if tier >= 2 && len(bangboo) > 0 {
			e := bangboo[rng.IntN(len(bangboo))]
			r.ItemID, r.Name = e.ID, e.Names[0]
		}
		rows = append(rows, r)
	}

	// ── 白銀之城（角色名取自官網角色介紹；星級與卡池歸屬為示範，不代表遊戲實際） ──
	silver5 := []string{"紅薔薇", "雷可司", "汀思黎", "摩戈", "庫拉蒂"}
	silver4 := []string{"阿芙", "爾閣", "法索", "勞倫", "邊沁", "格林", "古科", "考狄萊", "梭閃", "菲斯", "藍舌", "絆生"}
	sStart := time.Date(2026, 12, 14, 10, 0, 0, 0, time.Local)
	for _, p := range []struct {
		nt string
		n  int
	}{{"limited", 380}, {"motive", 120}, {"standard", 170}} {
		m := modelFor(gameSilver, p.nt)
		sim := &demoSim{m: m}
		for i := 1; i <= p.n; i++ {
			tm := sStart.Add(time.Duration(i*8*24*3600/p.n) * time.Second)
			tier := sim.next(rng)
			r := importRow{Game: gameSilver, UID: "demo-silver", NativeType: p.nt, RecordID: strconv.Itoa(i),
				TimeRaw: tm.Format("2006-01-02 15:04:05"), Name: "三或四星", Rank: 0, Count: 1}
			if tier == 2 {
				r.Rank, r.Name = 4, silver4[rng.IntN(len(silver4))]
			}
			if tier == 3 {
				r.Rank, r.Name = 5, silver5[rng.IntN(len(silver5))]
				if p.nt == "limited" {
					r.Name = "灰姑娘"
				}
				if p.nt == "limited" || p.nt == "motive" {
					r.ItemType = "f"
					if p.nt == "motive" {
						r.Name = "石中流火之謎"
					}
				}
			}
			// 限時池另有非限定五星（不重置限定計數）
			if (p.nt == "limited") && tier != 3 && rng.Float64() < 0.004 {
				r.Rank, r.Name, r.ItemType = 5, silver5[rng.IntN(len(silver5))], "o"
			}
			rows = append(rows, r)
		}
	}

	res := newImportResult()
	if err := st.importRows(rows, "demo", res); err != nil {
		t.Fatal(err)
	}
	t.Logf("示範資料：%v", res.Added)
}
