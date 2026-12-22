package main

// UP 判定：依卡池類型與時間範圍比對 UP 名單。
// 判定方式與名單資料來自 lgou2w/HoYo.Gacha（MIT / Apache-2.0），
// 判定規則參照其 tauri/src/business/prettized.rs。完整授權聲明由任務 7 處理。
//
// 名單來源：優先唯讀讀取 %LOCALAPPDATA%\com.lgou2w.hoyo.gacha.v1\GachaMetadata\LatestV2.json，
// 檔案不存在或解析失敗就用內嵌快照 metadata_snapshot.json。本程式不會寫入該資料夾。
//
// 快照產生方式：取 HoYo.Gacha 的 LatestV2.json（陣列）中 Business 為 1（星鐵）、2（絕區零）的項目，
// 只保留 Business、Id、Banners 三個欄位，再以緊湊 JSON 寫出（例如 node 的 JSON.stringify）。

import (
	_ "embed"
	"encoding/json"
	"math"
	"os"
	"path/filepath"
	"strconv"
	"sync"
	"time"
)

//go:embed metadata_snapshot.json
var metadataSnapshot []byte

// metadataPath 回傳 LatestV2.json 的路徑；測試可覆寫（回傳空字串視為不存在）。
var metadataPath = func() string {
	base := os.Getenv("LOCALAPPDATA")
	if base == "" {
		return ""
	}
	return filepath.Join(base, "com.lgou2w.hoyo.gacha.v1", "GachaMetadata", "LatestV2.json")
}

type upBanner struct {
	GachaType int
	Start     int64 // 毫秒
	End       int64 // 毫秒
	UpGolden  []int64
	Version   string
}

type rawBanner struct {
	GachaType int     `json:"GachaType"`
	StartTime string  `json:"StartTime"`
	EndTime   string  `json:"EndTime"`
	UpGolden  []int64 `json:"UpGolden"`
	Version   string  `json:"Version"`
}

type rawEntry struct {
	Business int         `json:"Business"`
	Banners  []rawBanner `json:"Banners"`
}

// upBook 以 Business（1 星鐵、2 絕區零）為鍵保存 banner 清單。
type upBook map[int][]upBanner

// parseUpBook 解析 LatestV2.json 格式；任何一個時間無法解析就整份視為失敗。
func parseUpBook(data []byte) (upBook, error) {
	var entries []rawEntry
	if err := json.Unmarshal(data, &entries); err != nil {
		return nil, err
	}
	book := upBook{}
	for _, e := range entries {
		for _, b := range e.Banners {
			st, err := time.Parse(time.RFC3339, b.StartTime)
			if err != nil {
				return nil, err
			}
			en, err := time.Parse(time.RFC3339, b.EndTime)
			if err != nil {
				return nil, err
			}
			book[e.Business] = append(book[e.Business], upBanner{
				GachaType: b.GachaType, Start: st.UnixMilli(), End: en.UnixMilli(),
				UpGolden: b.UpGolden, Version: b.Version,
			})
		}
	}
	return book, nil
}

// loadUpBook 優先讀檔，失敗退回內嵌快照。
func loadUpBook(path string) upBook {
	if path != "" {
		if data, err := os.ReadFile(path); err == nil {
			if book, err := parseUpBook(data); err == nil {
				return book
			}
		}
	}
	book, err := parseUpBook(metadataSnapshot)
	if err != nil {
		return upBook{}
	}
	return book
}

var (
	defaultUpBook upBook
	upBookOnce    sync.Once
)

// theUpBook 只載入一次。
func theUpBook() upBook {
	upBookOnce.Do(func() { defaultUpBook = loadUpBook(metadataPath()) })
	return defaultUpBook
}

// UpInfo 為單筆紀錄的 UP 判定結果。
type UpInfo struct {
	Known   bool   // 查得到 banner 且時間有效；false 時 Up 無意義
	Up      bool   // 金級是否為 UP
	Version string // banner 的版本，可為空
	HasUp   bool   // 該卡池類型在名單中是否有任何 UP 名單
}

// upResolverFor 建立某 Business 的判定函式；book 以函式延遲取得。
func upResolverFor(business int, book func() upBook) func(r Record) UpInfo {
	return func(r Record) UpInfo {
		banners := book()[business]
		nt, err := strconv.Atoi(r.PoolType)
		if err != nil {
			return UpInfo{}
		}
		var info UpInfo
		var found *upBanner
		for i := range banners {
			b := &banners[i]
			if b.GachaType != nt {
				continue
			}
			if len(b.UpGolden) > 0 {
				info.HasUp = true
			}
			if found == nil && r.TimeMs > 0 && b.Start <= r.TimeMs && r.TimeMs <= b.End {
				found = b
			}
		}
		if found == nil {
			return info
		}
		info.Known = true
		info.Version = found.Version
		for _, id := range found.UpGolden {
			if strconv.FormatInt(id, 10) == r.ItemID {
				info.Up = true
				break
			}
		}
		return info
	}
}

func round2(x float64) float64 { return math.Round(x*100) / 100 }
