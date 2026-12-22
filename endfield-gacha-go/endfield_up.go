package main

// 終末地 UP 判定：以 ArkMetaData 的卡池表（卡池 ID → UP 6★ ID）內嵌快照判斷。
// 快照沒有的卡池（例如較新的卡池）一律視為未知，不計入歪／不歪。

import (
	_ "embed"
	"encoding/json"
	"strings"
	"sync"
)

//go:embed endfield_pools.json
var endfieldPoolsJSON []byte

type endfieldPoolBook struct {
	Source string            `json:"source"`
	Date   string            `json:"date"`
	Pools  map[string]string `json:"pools"` // poolId → up6Id
}

var (
	endfieldBook     endfieldPoolBook
	endfieldBookOnce sync.Once
)

func theEndfieldBook() endfieldPoolBook {
	endfieldBookOnce.Do(func() {
		if err := json.Unmarshal(endfieldPoolsJSON, &endfieldBook); err != nil || endfieldBook.Pools == nil {
			endfieldBook.Pools = map[string]string{}
		}
	})
	return endfieldBook
}

// endfieldUpTypes 為有 UP 的終末地卡池類型。基礎、啟程沒有 UP。
var endfieldUpTypes = map[string]bool{
	"E_CharacterGachaPoolType_Special": true,
	"E_CharacterGachaPoolType_Rerun":   true,
	"E_CharacterGachaPoolType_Joint":   true,
	"weapon_special":                   true,
	"weapon_rerun":                     true,
	"weapon_constant":                  true,
}

// endfieldUpResolver 依卡池 ID 判定；不在快照內的卡池 Known 為 false。
func endfieldUpResolver(r Record) UpInfo {
	info := UpInfo{HasUp: endfieldUpTypes[r.PoolType]}
	if !info.HasUp || r.PoolID == "" {
		return info
	}
	up, ok := theEndfieldBook().Pools[r.PoolID]
	if !ok || up == "" {
		return info
	}
	info.Known = true
	info.Up = r.ItemID == up
	return info
}

// endfieldForcedUp 回報該卡池類型是否有「單一卡池 120 抽內必得 UP」的規則（角色卡池）。
// 這種保證出的 UP 不是 50/50 的結果，不計入不歪率。
func endfieldForcedUp(poolType string) bool {
	return strings.HasPrefix(poolType, "E_CharacterGachaPoolType_")
}
