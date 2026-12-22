package main

// ef-webview 抽卡紀錄 API。
// 注意：token 以原始（未編碼）形式保存，只在這裡組 URL 時用 url.Values 編碼一次。

import (
	"encoding/json"
	"errors"
	"fmt"
	"math/rand"
	"net/url"
	"strings"
	"time"
)

var ErrTokenExpired = errors.New("抽卡 token 已失效（40100）")

const apiLang = "zh-tw"

// 角色池類型（/api/record/char/meta 失敗時的後備清單）
var charPoolTypes = []string{
	"E_CharacterGachaPoolType_Special",
	"E_CharacterGachaPoolType_Rerun",
	"E_CharacterGachaPoolType_Joint",
	"E_CharacterGachaPoolType_Standard",
	"E_CharacterGachaPoolType_Beginner",
}

// 限定申領池 poolId 形如 weponbox_1_0_1，重構申領形如 rerun_wpn_xxx，常駐帶 constant
func weaponPoolType(poolID, apiType string) string {
	t := strings.ToLower(apiType)
	if t == "special" || t == "constant" || t == "rerun" {
		return "weapon_" + t
	}
	v := strings.ToLower(poolID)
	switch {
	case strings.Contains(v, "constant"):
		return "weapon_constant"
	case strings.HasPrefix(v, "rerun") || strings.Contains(v, "rerun_"):
		return "weapon_rerun"
	}
	return "weapon_special"
}

type gachaClient struct {
	provider string
	serverID string
	token    string
	// 第一次遇到 40100 時嘗試 confirm_server 一次
	confirmed bool
}

type apiResp struct {
	Code int             `json:"code"`
	Msg  string          `json:"msg"`
	Data json.RawMessage `json:"data"`
}

// gachaBaseURL 回傳 ef-webview 的基底網址；測試可覆寫。
var gachaBaseURL = func(provider string) string { return "https://ef-webview." + provider + ".com" }

// classifyGacha 終末地 API：40100 過期（不重試）、其他非 0 碼視為可重試的 API 錯誤。
func classifyGacha(status int, body []byte) error {
	var r apiResp
	if err := json.Unmarshal(body, &r); err != nil {
		return fmt.Errorf("HTTP %d，回應無法解析", status)
	}
	switch r.Code {
	case 0:
		return nil
	case 40100:
		return ErrTokenExpired
	}
	return fmt.Errorf("API 錯誤 %d：%s", r.Code, r.Msg)
}

func (c *gachaClient) get(path string, q url.Values, out any) error {
	if q == nil {
		q = url.Values{}
	}
	q.Set("lang", apiLang)
	q.Set("token", c.token)
	q.Set("server_id", c.serverID)
	u := gachaBaseURL(c.provider) + path + "?" + q.Encode()
	hdr := map[string]string{"User-Agent": userAgent}

	for {
		_, b, err := doRequest("GET", u, nil, hdr, classifyGacha, c.token)
		if errors.Is(err, ErrTokenExpired) && !c.confirmed {
			// 第一次遇到 40100 時嘗試 confirm_server 一次（confirmed 旗標確保不會無限迴圈）
			c.confirmed = true
			if confirmServer(c.provider, c.token, c.serverID) == nil {
				continue
			}
		}
		if err != nil {
			if errors.Is(err, ErrTokenExpired) {
				return ErrTokenExpired
			}
			return err
		}
		var r apiResp
		if err := json.Unmarshal(b, &r); err != nil {
			return fmt.Errorf("回應無法解析")
		}
		return json.Unmarshal(r.Data, out)
	}
}

// Record 為正規化後的單筆抽卡紀錄（角色與武器共用）。
type Record struct {
	Game     string // accounts.game；空字串視為終末地
	Category string // 通用類別（records.category）
	Tier     int    // 通用 tier：3 金、2 紫、1 藍，0 為未知
	Kind     string // char | weapon
	PoolType string
	PoolID   string
	PoolName string
	SeqID    string
	ItemID   string
	ItemName string
	ItemType string
	Rarity   int
	IsFree   bool
	IsNew    bool
	Gift     bool // kind 以 gift 開頭的贈禮紀錄，不計入統計
	GachaTs  string
	TimeMs   int64 // 紀錄時間（毫秒），0 表示未知
	Raw      string
}

func str(m map[string]any, k string) string {
	switch v := m[k].(type) {
	case string:
		return v
	case float64:
		return fmt.Sprintf("%.0f", v)
	case json.Number:
		return v.String()
	}
	return ""
}

func num(m map[string]any, k string) int {
	switch v := m[k].(type) {
	case float64:
		return int(v)
	case string:
		var n int
		fmt.Sscanf(v, "%d", &n)
		return n
	}
	return 0
}

func boolean(m map[string]any, k string) bool {
	switch v := m[k].(type) {
	case bool:
		return v
	case float64:
		return v != 0
	case string:
		return v == "1" || v == "true"
	}
	return false
}

func parseRecord(kind, poolType string, raw json.RawMessage) Record {
	var m map[string]any
	_ = json.Unmarshal(raw, &m)
	r := Record{
		Game: gameEndfield,
		Kind: kind, PoolType: poolType,
		PoolID: str(m, "poolId"), PoolName: str(m, "poolName"), SeqID: str(m, "seqId"),
		Rarity: num(m, "rarity"), IsFree: boolean(m, "isFree"), IsNew: boolean(m, "isNew"),
		GachaTs: str(m, "gachaTs"), Raw: string(raw),
		Gift: strings.HasPrefix(str(m, "kind"), "gift"),
	}
	if kind == "char" {
		r.ItemID, r.ItemName = str(m, "charId"), str(m, "charName")
	} else {
		r.ItemID, r.ItemName = str(m, "weaponId"), str(m, "weaponName")
		if r.PoolType == "" {
			r.PoolType = weaponPoolType(r.PoolID, str(m, "poolType"))
		}
	}
	if r.ItemName == "" {
		r.ItemName = str(m, "nameText")
	}
	r.Category = categoryOf(r.Kind, r.PoolType)
	r.Tier = tierOf(r.Rarity)
	return r
}

type pageData struct {
	List    []json.RawMessage `json:"list"`
	HasMore bool              `json:"hasMore"`
}

// fetchAll 依 seq_id 游標翻頁；遇到已存在的紀錄就停止（增量同步）。
func (c *gachaClient) fetchAll(path string, extra url.Values, kind, poolType string,
	known func(seq string) bool, onPage func(page int)) ([]Record, error) {

	var out []Record
	cursor := ""
	for page := 1; ; page++ {
		if onPage != nil {
			onPage(page)
		}
		q := url.Values{}
		for k, v := range extra {
			q[k] = v
		}
		if cursor != "" {
			q.Set("seq_id", cursor)
		}
		var d pageData
		if err := c.get(path, q, &d); err != nil {
			return out, err
		}
		if len(d.List) == 0 {
			return out, nil
		}
		hitKnown := false
		for _, raw := range d.List {
			r := parseRecord(kind, poolType, raw)
			if r.SeqID == "" {
				continue
			}
			if known(r.SeqID) {
				hitKnown = true
				continue
			}
			out = append(out, r)
		}
		last := parseRecord(kind, poolType, d.List[len(d.List)-1])
		if hitKnown || !d.HasMore || last.SeqID == "" || last.SeqID == cursor {
			return out, nil
		}
		cursor = last.SeqID
		time.Sleep(time.Duration(500+rand.Intn(500)) * time.Millisecond)
	}
}

func (c *gachaClient) charPoolTypes() []string {
	var d struct {
		Tabs []struct {
			PoolType string `json:"poolType"`
		} `json:"tabs"`
	}
	if err := c.get("/api/record/char/meta", nil, &d); err != nil || len(d.Tabs) == 0 {
		return charPoolTypes
	}
	seen := map[string]bool{}
	var out []string
	for _, t := range d.Tabs {
		if t.PoolType != "" && !seen[t.PoolType] {
			seen[t.PoolType] = true
			out = append(out, t.PoolType)
		}
	}
	return out
}

type weaponPool struct {
	PoolID   string `json:"poolId"`
	PoolName string `json:"poolName"`
	PoolType string `json:"poolType"`
}

func (c *gachaClient) weaponPools() ([]weaponPool, error) {
	var d []weaponPool
	err := c.get("/api/record/weapon/pool", nil, &d)
	return d, err
}
