package main

// UIGF v4 匯入：先完整解析並驗證，通過後才在單一交易內寫入。

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"strconv"
	"strings"
	"time"
)

// flex 接受 JSON 字串或數字，一律存成字串。
type flex string

func (f *flex) UnmarshalJSON(b []byte) error {
	b = bytes.TrimSpace(b)
	if string(b) == "null" {
		*f = ""
		return nil
	}
	if len(b) > 0 && b[0] == '"' {
		var s string
		if err := json.Unmarshal(b, &s); err != nil {
			return err
		}
		*f = flex(strings.TrimSpace(s))
		return nil
	}
	var n json.Number
	if err := json.Unmarshal(b, &n); err != nil {
		return errors.New("欄位不是字串或數字")
	}
	*f = flex(n.String())
	return nil
}

type uigfItem struct {
	GachaID   flex `json:"gacha_id"`
	GachaType flex `json:"gacha_type"`
	ItemID    flex `json:"item_id"`
	Count     flex `json:"count"`
	Time      flex `json:"time"`
	Name      flex `json:"name"`
	ItemType  flex `json:"item_type"`
	RankType  flex `json:"rank_type"`
	ID        flex `json:"id"`
}

type uigfBlock struct {
	UID      flex              `json:"uid"`
	Timezone flex              `json:"timezone"`
	Lang     flex              `json:"lang"`
	List     []json.RawMessage `json:"list"`
}

type uigfFile struct {
	Info struct {
		Version flex `json:"version"`
	} `json:"info"`
	Nap   []uigfBlock `json:"nap"`
	Hkrpg []uigfBlock `json:"hkrpg"`
	Hk4e  []uigfBlock `json:"hk4e"`
	Ugc   []uigfBlock `json:"hk4e_ugc"`
}

// parseUIGF 解析 UIGF v4；任何錯誤都回傳繁體中文訊息，且不產生任何列。
func parseUIGF(data []byte) ([]importRow, map[string]int, error) {
	var f uigfFile
	if err := json.Unmarshal(data, &f); err != nil {
		return nil, nil, fmt.Errorf("UIGF 檔案格式錯誤：%v", err)
	}
	v := string(f.Info.Version)
	if v == "" {
		return nil, nil, errors.New("UIGF 檔案缺少 info.version")
	}
	if v != "v4" && !strings.HasPrefix(v, "v4.") {
		return nil, nil, fmt.Errorf("不支援的 UIGF 版本：%s（只接受 v4.x）", v)
	}
	skipped := map[string]int{}
	for name, bs := range map[string][]uigfBlock{"hk4e": f.Hk4e, "hk4e_ugc": f.Ugc} {
		for _, b := range bs {
			skipped[name] += len(b.List)
		}
	}
	var out []importRow
	for _, sec := range []struct {
		name, game string
		blocks     []uigfBlock
	}{{"nap", gameZZZ, f.Nap}, {"hkrpg", gameHSR, f.Hkrpg}} {
		for bi, b := range sec.blocks {
			if b.UID == "" {
				return nil, nil, fmt.Errorf("%s 區塊 %d 缺少 uid", sec.name, bi+1)
			}
			tz := 0.0
			if b.Timezone != "" {
				var err error
				if tz, err = strconv.ParseFloat(string(b.Timezone), 64); err != nil {
					return nil, nil, fmt.Errorf("%s 區塊 %d 的 timezone 不是數字：%s", sec.name, bi+1, b.Timezone)
				}
			}
			loc := time.FixedZone("uigf", int(tz*3600))
			for i, rawItem := range b.List {
				var it uigfItem
				if err := json.Unmarshal(rawItem, &it); err != nil {
					return nil, nil, fmt.Errorf("%s 區塊 %d 第 %d 筆格式錯誤：%v", sec.name, bi+1, i+1, err)
				}
				if it.ID == "" || it.GachaType == "" || it.RankType == "" {
					return nil, nil, fmt.Errorf("%s 區塊 %d 第 %d 筆缺少必要欄位（id、gacha_type、rank_type）", sec.name, bi+1, i+1)
				}
				rank, err := strconv.Atoi(string(it.RankType))
				if err != nil {
					return nil, nil, fmt.Errorf("%s 區塊 %d 第 %d 筆的 rank_type 不是整數：%s", sec.name, bi+1, i+1, it.RankType)
				}
				cnt := 1
				if it.Count != "" {
					if cnt, err = strconv.Atoi(string(it.Count)); err != nil {
						return nil, nil, fmt.Errorf("%s 區塊 %d 第 %d 筆的 count 不是整數：%s", sec.name, bi+1, i+1, it.Count)
					}
				}
				var ms int64
				if it.Time != "" {
					t, err := time.ParseInLocation("2006-01-02 15:04:05", string(it.Time), loc)
					if err != nil {
						return nil, nil, fmt.Errorf("%s 區塊 %d 第 %d 筆的 time 格式錯誤：%s", sec.name, bi+1, i+1, it.Time)
					}
					ms = t.UnixMilli()
				}
				out = append(out, importRow{Game: sec.game, UID: string(b.UID), NativeType: string(it.GachaType),
					PoolID: string(it.GachaID), RecordID: string(it.ID), ItemID: string(it.ItemID), Name: string(it.Name),
					ItemType: string(it.ItemType), Lang: string(b.Lang), TimeRaw: string(it.Time), TimeMs: ms,
					Rank: rank, Count: cnt, Raw: string(rawItem)})
			}
		}
	}
	return out, skipped, nil
}

// importUIGF 讀取並匯入 UIGF v4 檔案。
func (s *Store) importUIGF(path string) (*ImportResult, error) {
	data, err := os.ReadFile(path)
	if err != nil {
		return nil, fmt.Errorf("找不到或無法讀取 UIGF 檔案：%s", path)
	}
	rows, skipped, err := parseUIGF(data)
	if err != nil {
		return nil, err
	}
	res := newImportResult()
	for k, n := range skipped {
		res.Skipped[k] = n
	}
	if err := s.importRows(rows, "uigf", res); err != nil {
		return nil, fmt.Errorf("寫入失敗，未寫入任何資料：%w", err)
	}
	return res, nil
}
