package main

// 統計規則（與 bhaoo/endfield-gacha 一致）：
//   - 贈禮紀錄（kind = gift*）不計入
//   - 免費抽（isFree，加急招募）不計入保底；免費抽出的 6★ 也不重置保底
//   - 保底依 native_type 共享，上限由遊戲登記表（games.go）決定
//   - 只看 tier（3 金、2 紫、1 藍），不看各遊戲的原始星級

import "sort"

type SixStar struct {
	Name     string `json:"name"`
	ItemID   string `json:"itemId,omitempty"`
	Pity     int    `json:"pity"`
	IsFree   bool   `json:"isFree"`
	IsNew    bool   `json:"isNew"`
	PoolName string `json:"poolName"`
	GachaTs  string `json:"gachaTs"`
	Up       *bool  `json:"up,omitempty"`      // 是否為 UP；nil 表示未知或不適用
	Version  string `json:"version,omitempty"` // 所屬版本
}

type BannerCount struct {
	PoolID   string `json:"poolId"`
	PoolName string `json:"poolName"`
	Pulls    int    `json:"pulls"`
	Six      int    `json:"six"`
}

type PoolStats struct {
	Kind          string        `json:"kind"`
	PoolType      string        `json:"poolType"`
	Name          string        `json:"name"`
	Total         int           `json:"total"`
	Paid          int           `json:"paid"`
	Free          int           `json:"free"`
	Six           int           `json:"six"`
	Five          int           `json:"five"`
	Four          int           `json:"four"`
	Pity          int           `json:"pity"`
	PityMax       int           `json:"pityMax"`
	FeaturedLimit int           `json:"featuredLimit,omitempty"`
	SinceFeatured *int          `json:"sinceFeatured,omitempty"`
	AvgSix        float64       `json:"avgSix"`
	SixList       []SixStar     `json:"sixList"`
	Banners       []BannerCount `json:"banners"`
	Rating        *Rating       `json:"rating,omitempty"` // 運氣評價（理論值）；沒有機率模型的卡池為 nil
	Players       []PlayerAvg   `json:"players,omitempty"`     // 公開網站的玩家統計（自願上傳者）
	PlayersNote   string        `json:"playersNote,omitempty"` // 查不到玩家統計時的說明

	// UP 相關欄位：只有遊戲掛了 UpResolver 才會輸出。
	HasUp      bool    `json:"hasUp,omitempty"`
	UpCount    int     `json:"upCount,omitempty"`
	UpAvg      float64 `json:"upAvg,omitempty"`
	UpWinCount int     `json:"upWinCount,omitempty"`
	UpWinRate  float64 `json:"upWinRate,omitempty"`
	UpTrials   int     `json:"upTrials,omitempty"`  // 計入不歪率的次數（獨立 50/50 的遊戲才有）
	UpUnknown  int     `json:"upUnknown,omitempty"` // 卡池不在 UP 名單內、無法判定的金

	game string // 所屬遊戲，僅供排序

	sinceUp    int  // 上一個 UP 之後已用的付費抽數
	upSpent    int  // 各次 UP 所用抽數的總和
	prevGoldUp bool // 上一金是否為 UP（未知視為否）
	bannerUp   map[string]bool // 各卡池 ID 是否已出過 UP（120 抽必得 UP 的判定用）
}

// computeStats 輸入需依時間由舊到新排序。
func computeStats(recs []Record) []PoolStats {
	byKey := map[string]*PoolStats{}
	bannerIdx := map[string]map[string]int{}
	var keys []string
	for _, r := range recs {
		if r.Gift {
			continue
		}
		k := r.Game + "|" + r.PoolType
		ps := byKey[k]
		if ps == nil {
			ps = &PoolStats{Kind: kindOf(r.Category), PoolType: r.PoolType, Name: poolTypeName(r.Game, r.PoolType),
				PityMax: pityMaxFor(r.Game, r.PoolType),
				SixList: []SixStar{}, Banners: []BannerCount{}}
			ps.game = r.Game
			if g := gameOf(r.Game); g != nil {
				ps.FeaturedLimit = g.FeaturedLimits[r.PoolType]
			}
			if up := gameOf(r.Game).upResolver(); up != nil {
				ps.HasUp = up(Record{Game: r.Game, PoolType: r.PoolType}).HasUp
			}
			byKey[k] = ps
			bannerIdx[k] = map[string]int{}
			keys = append(keys, k)
		}
		ps.Total++
		// 從有明確標示的限定五星起算。未知五星打斷可判讀區間。
		if ps.FeaturedLimit > 0 {
			if ps.SinceFeatured != nil {
				(*ps.SinceFeatured)++
			}
			if r.Tier == 3 {
				switch r.ItemType {
				case "f":
					ps.SinceFeatured = new(int)
				case "o": // 非限定五星不重置限定計數
				default:
					ps.SinceFeatured = nil
				}
			}
		}
		if r.IsFree {
			ps.Free++
		} else {
			ps.Paid++
			ps.Pity++
			ps.sinceUp++
		}

		bi, ok := bannerIdx[k][r.PoolID]
		if !ok {
			bi = len(ps.Banners)
			bannerIdx[k][r.PoolID] = bi
			ps.Banners = append(ps.Banners, BannerCount{PoolID: r.PoolID, PoolName: r.PoolName})
		}
		ps.Banners[bi].Pulls++

		switch r.Tier {
		case 3:
			ps.Six++
			ps.Banners[bi].Six++
			six := SixStar{Name: r.ItemName, ItemID: r.ItemID, Pity: ps.Pity, IsFree: r.IsFree,
				IsNew: r.IsNew, PoolName: r.PoolName, GachaTs: r.GachaTs}
			if up := gameOf(r.Game).upResolver(); up != nil {
				info := up(r)
				isUp := false
				if info.Known {
					u := info.Up
					six.Up, six.Version, isUp = &u, info.Version, u
				} else if ps.HasUp {
					ps.UpUnknown++
				}
				if isUp {
					ps.UpCount++
					ps.upSpent += ps.sinceUp
					ps.sinceUp = 0
				}
				if gameOf(r.Game).UpIndependent {
					// 每個付費金都是獨立的 50/50；單一卡池 120 抽保證的 UP 不算。
					if info.Known {
						if ps.bannerUp == nil {
							ps.bannerUp = map[string]bool{}
						}
						forced := isUp && endfieldForcedUp(r.PoolType) && ps.Banners[bi].Pulls >= 120 && !ps.bannerUp[r.PoolID]
						if !r.IsFree && !forced {
							ps.UpTrials++
							if isUp {
								ps.UpWinCount++
							}
						}
						if isUp {
							ps.bannerUp[r.PoolID] = true
						}
					}
				} else if isUp && (len(ps.SixList) == 0 || ps.prevGoldUp) {
					ps.UpWinCount++
				}
				ps.prevGoldUp = isUp
			}
			ps.SixList = append(ps.SixList, six)
			if !r.IsFree {
				ps.Pity = 0
			}
		case 2:
			ps.Five++
		case 1:
			ps.Four++
		}
	}

	out := make([]PoolStats, 0, len(keys))
	for _, k := range keys {
		ps := byKey[k]
		paidSix := 0
		for _, s := range ps.SixList {
			if !s.IsFree {
				paidSix++
			}
		}
		if paidSix > 0 {
			ps.AvgSix = float64(ps.Paid-ps.Pity) / float64(paidSix)
		}
		if ps.HasUp {
			if ps.UpCount > 0 {
				ps.UpAvg = round2(float64(ps.upSpent) / float64(ps.UpCount))
			}
			if gameOf(ps.game).UpIndependent {
				if ps.UpTrials > 0 {
					ps.UpWinRate = round2(float64(ps.UpWinCount) / float64(ps.UpTrials) * 100)
				}
			} else if d := ps.Six - ps.UpCount + ps.UpWinCount; d > 0 {
				ps.UpWinRate = round2(float64(ps.UpWinCount) / float64(d) * 100)
			}
		}
		out = append(out, *ps)
	}
	// 依登記表的顯示順序；順序相同（例如不認得的類型）時角色在前
	sort.SliceStable(out, func(i, j int) bool {
		oi, oj := categoryOrder(out[i].game, out[i].PoolType), categoryOrder(out[j].game, out[j].PoolType)
		if oi != oj {
			return oi < oj
		}
		return out[i].Kind == "char" && out[j].Kind != "char"
	})
	return out
}
