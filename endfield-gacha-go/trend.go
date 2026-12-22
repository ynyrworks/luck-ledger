package main

// 抽卡趨勢：依月、依日彙總各星級抽數，供前端畫趨勢圖。
// 時間優先用紀錄原文（伺服器顯示時間，不做時區換算）；原文是時間戳時才用本機時區換算。

import (
	"sort"
	"strings"
	"time"
)

type TrendBucket struct {
	Key   string `json:"key"`   // 2026-01 或 2026-01-31
	Total int    `json:"total"` // 不含贈禮
	T3    int    `json:"t3"`
	T2    int    `json:"t2"`
	T1    int    `json:"t1"`
	T0    int    `json:"t0"` // 星級未知
}

type Trend struct {
	Months  []TrendBucket `json:"months"`
	Days    []TrendBucket `json:"days"`
	Unknown int           `json:"unknown"` // 沒有時間的抽數
}

var wallLayouts = []string{"2006-01-02 15:04:05", "2006/01/02 15:04:05", "2006-01-02T15:04:05", "2006-1-2 15:04:05", "2006/1/2 15:04:05", "2006-01-02"}

// recordDay 回傳 YYYY-MM-DD；無法判定回傳空字串。
func recordDay(r Record) string {
	raw := strings.TrimSpace(r.GachaTs)
	for _, l := range wallLayouts {
		if len(raw) >= len("2006-1-2") {
			if t, err := time.Parse(l, raw); err == nil {
				return t.Format("2006-01-02")
			}
		}
	}
	ms := r.TimeMs
	if ms == 0 {
		ms = parseTimeMs(raw)
	}
	if ms <= 0 {
		return ""
	}
	return time.UnixMilli(ms).In(time.Local).Format("2006-01-02")
}

func computeTrend(recs []Record) Trend {
	months, days := map[string]*TrendBucket{}, map[string]*TrendBucket{}
	tr := Trend{Months: []TrendBucket{}, Days: []TrendBucket{}}
	add := func(m map[string]*TrendBucket, key string, tier int) {
		b := m[key]
		if b == nil {
			b = &TrendBucket{Key: key}
			m[key] = b
		}
		b.Total++
		switch tier {
		case 3:
			b.T3++
		case 2:
			b.T2++
		case 1:
			b.T1++
		default:
			b.T0++
		}
	}
	for _, r := range recs {
		if r.Gift {
			continue
		}
		d := recordDay(r)
		if d == "" {
			tr.Unknown++
			continue
		}
		add(days, d, r.Tier)
		add(months, d[:7], r.Tier)
	}
	flat := func(m map[string]*TrendBucket) []TrendBucket {
		out := make([]TrendBucket, 0, len(m))
		for _, b := range m {
			out = append(out, *b)
		}
		sort.Slice(out, func(i, j int) bool { return out[i].Key < out[j].Key })
		return out
	}
	tr.Months, tr.Days = flat(months), flat(days)
	return tr
}
