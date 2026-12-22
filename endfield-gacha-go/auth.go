package main

// 鷹角通行證認證流程（參考 bhaoo/endfield-gacha 的公開做法）：
//
//	帳號 token（登入 user.gryphline.com / user.hypergryph.com 後取得，長效）
//	  → as.{p}.com/user/oauth2/v2/grant           換 OAuth token
//	  → binding-api-account-prod.{p}.com/.../binding_list   取得 uid 與角色
//	  → binding-api-account-prod.{p}.com/.../u8_token_by_uid 換抽卡用 u8 token（短效）
//
// 這樣就不必再從遊戲 log 撈 token（新版遊戲已不寫入網址）。

import (
	"encoding/json"
	"errors"
	"fmt"
	"net/url"
	"strconv"
	"strings"
)

const userAgent = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36"

// Provider: "gryphline"（國際服）或 "hypergryph"（國服）
func validProvider(p string) bool { return p == "gryphline" || p == "hypergryph" }

func oauthAppCode(p string) string {
	if p == "gryphline" {
		return "3dacefa138426cfe"
	}
	return "be36d44aa36bfb5b"
}

// LoginURL 給使用者在自己瀏覽器登入用；TokenURL 登入後打開即可看到帳號 token（data.content）。
func loginURL(p string) string { return "https://user." + p + ".com/" }
func tokenURL(p string) string {
	if p == "gryphline" {
		return "https://web-api.gryphline.com/cookie_store/account_token"
	}
	return "https://web-api.hypergryph.com/account/info/hg"
}

// flexString 可同時接受 JSON 字串或數字。
type flexString string

func (f *flexString) UnmarshalJSON(b []byte) error {
	if len(b) > 0 && b[0] == '"' {
		var s string
		if err := json.Unmarshal(b, &s); err != nil {
			return err
		}
		*f = flexString(s)
		return nil
	}
	if string(b) == "null" {
		*f = ""
		return nil
	}
	*f = flexString(strings.TrimSpace(string(b)))
	return nil
}

type hgResp struct {
	Status *int            `json:"status"`
	Code   *int            `json:"code"`
	Msg    string          `json:"msg"`
	Msg2   string          `json:"message"`
	Data   json.RawMessage `json:"data"`
}

func (r *hgResp) ok() bool {
	if r.Status != nil {
		return *r.Status == 0
	}
	if r.Code != nil {
		return *r.Code == 0
	}
	return false
}

func (r *hgResp) errCode() string {
	if r.Status != nil {
		return strconv.Itoa(*r.Status)
	}
	if r.Code != nil {
		return strconv.Itoa(*r.Code)
	}
	return "?"
}

func doHG(method, u string, body any, data any) error {
	var bodyB []byte
	hdr := map[string]string{"User-Agent": userAgent}
	var secrets []string
	if body != nil {
		bodyB, _ = json.Marshal(body)
		hdr["Content-Type"] = "application/json;charset=UTF-8"
		if m, ok := body.(map[string]any); ok {
			if t, ok := m["token"].(string); ok {
				secrets = append(secrets, t)
			}
		}
	}
	if pu, err := url.Parse(u); err == nil {
		if t := pu.Query().Get("token"); t != "" {
			secrets = append(secrets, t)
		}
	}
	// 只重試網路錯誤、5xx、429；業務錯誤（帳號 token 無效等）是確定性的，不重試
	var r hgResp
	status, raw, err := doRequest(method, u, bodyB, hdr, func(status int, raw []byte) error {
		if status >= 500 {
			return fmt.Errorf("HTTP %d", status)
		}
		return nil
	}, secrets...)
	if err != nil {
		return err
	}
	if err := json.Unmarshal(raw, &r); err != nil {
		return fmt.Errorf("HTTP %d，回應無法解析", status)
	}
	if !r.ok() {
		msg := r.Msg
		if msg == "" {
			msg = r.Msg2
		}
		return errors.New(redact(fmt.Sprintf("%s 回傳錯誤（HTTP %d / %s）：%s", hostOf(u), status, r.errCode(), msg), secrets...))
	}
	if data != nil {
		return json.Unmarshal(r.Data, data)
	}
	return nil
}

func hostOf(u string) string {
	if p, err := url.Parse(u); err == nil {
		return p.Host
	}
	return u
}

// normalizeAccountToken 接受純 token，或直接貼上 token 頁的整段 JSON。
func normalizeAccountToken(s string) string {
	s = strings.TrimSpace(s)
	if strings.HasPrefix(s, "{") {
		var v struct {
			Data struct {
				Content string `json:"content"`
				Token   string `json:"token"`
			} `json:"data"`
		}
		if json.Unmarshal([]byte(s), &v) == nil {
			if v.Data.Content != "" {
				return v.Data.Content
			}
			return v.Data.Token
		}
	}
	return strings.Trim(s, "\"' \r\n\t")
}

func grantOAuth(p, accountToken string) (string, error) {
	var d struct {
		Token string `json:"token"`
	}
	err := doHG("POST", "https://as."+p+".com/user/oauth2/v2/grant", map[string]any{
		"type": 1, "appCode": oauthAppCode(p), "token": accountToken,
	}, &d)
	if err != nil {
		return "", fmt.Errorf("帳號 token 換取授權失敗（token 可能已失效，請重新登入取得）：%w", err)
	}
	if d.Token == "" {
		return "", errors.New("授權回應缺少 token")
	}
	return d.Token, nil
}

type Role struct {
	ServerID   flexString `json:"serverId"`
	ServerName string     `json:"serverName"`
	NickName   string     `json:"nickName"`
	Nickname   string     `json:"nickname"`
	RoleID     flexString `json:"roleId"`
}

func (r Role) Name() string {
	if r.NickName != "" {
		return r.NickName
	}
	return r.Nickname
}

type Binding struct {
	UID   flexString `json:"uid"`
	Roles []Role     `json:"roles"`
}

func bindingList(p, oauth string) ([]Binding, error) {
	q := url.Values{"token": {oauth}, "appCode": {"endfield"}}
	var d struct {
		List []struct {
			AppCode     string    `json:"appCode"`
			BindingList []Binding `json:"bindingList"`
		} `json:"list"`
	}
	err := doHG("GET", "https://binding-api-account-prod."+p+".com/account/binding/v1/binding_list?"+q.Encode(), nil, &d)
	if err != nil {
		return nil, fmt.Errorf("取得綁定角色失敗：%w", err)
	}
	for _, a := range d.List {
		if a.AppCode == "endfield" {
			return a.BindingList, nil
		}
	}
	if len(d.List) > 0 {
		return d.List[0].BindingList, nil
	}
	return nil, nil
}

func u8TokenByUID(p, uid, oauth string) (string, error) {
	var d struct {
		Token string `json:"token"`
	}
	err := doHG("POST", "https://binding-api-account-prod."+p+".com/account/binding/v1/u8_token_by_uid",
		map[string]any{"uid": uid, "token": oauth}, &d)
	if err != nil {
		return "", fmt.Errorf("換取抽卡 token 失敗：%w", err)
	}
	if d.Token == "" {
		return "", errors.New("u8 token 回應為空")
	}
	return d.Token, nil
}

// u8BaseURL 測試可覆寫。
var u8BaseURL = func(p string) string { return "https://u8." + p + ".com" }

// confirmServer 部分情況下 u8 token 需先確認伺服器才能查紀錄（ak-endfield-gacha-link-gen 的做法）。
func confirmServer(p, u8, serverID string) error {
	return doHG("POST", u8BaseURL(p)+"/game/role/v1/confirm_server",
		map[string]any{"token": u8, "serverId": serverID}, nil)
}

// queryRoleList 用 u8 token 反查 uid / 角色（手動貼 u8 token 時使用）。
func queryRoleList(p, u8, serverID string) (string, []Role, error) {
	var d struct {
		UID   flexString `json:"uid"`
		Roles []Role     `json:"roles"`
	}
	err := doHG("POST", "https://u8."+p+".com/game/role/v1/query_role_list",
		map[string]any{"token": u8, "serverId": serverID}, &d)
	return string(d.UID), d.Roles, err
}

// effectiveServerID 國服固定 "1"；國際服用角色的 serverId（亞服 2、歐美 3）。
func effectiveServerID(p, roleServerID string) string {
	if p == "hypergryph" {
		return "1"
	}
	if roleServerID == "" {
		return "2"
	}
	return roleServerID
}
