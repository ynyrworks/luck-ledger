package main

import (
	"crypto/subtle"
	_ "embed"
	"encoding/csv"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
)

//go:embed web/index.html
var indexHTML string

//go:embed web/charts.js
var chartsJS string

type server struct {
	store   *Store
	sync    *syncer
	secret  string
	baseDir string

	iconsOnce sync.Once
	iconStore *iconCache
}

// icons 延遲建立圖片快取（測試建立的 server 沒有預先設定）。
func (s *server) icons() *iconCache {
	s.iconsOnce.Do(func() {
		if s.iconStore == nil {
			s.iconStore = newIconCache(s.baseDir)
		}
	})
	return s.iconStore
}

func (s *server) routes() http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /{$}", s.index)
	api := func(pattern string, h func(*http.Request) (any, error)) {
		mux.HandleFunc(pattern, s.guard(h))
	}
	api("GET /api/games", func(*http.Request) (any, error) { return gameViews(), nil })
	api("GET /api/accounts", s.listAccounts)
	api("POST /api/login", s.login)
	api("POST /api/manual", s.manual)
	api("DELETE /api/accounts/{id}", s.deleteAccount)
	api("POST /api/accounts/{id}/forget-token", s.forgetToken)
	api("POST /api/sync/{id}", s.startSync)
	api("GET /api/sync/status", func(*http.Request) (any, error) { return s.sync.status(), nil })
	api("GET /api/stats/{id}", s.stats)
	api("GET /api/records/{id}", s.records)
	api("GET /api/legacy", s.legacyCandidates)
	api("POST /api/import/hoyo", s.importHoyo)
	api("POST /api/import/uigf", s.importUIGF)
	api("POST /api/import/silverpalace", s.importSilver)
	api("POST /api/silverpalace/direct", s.silverDirect)
	api("POST /api/silverpalace/oneclick", s.silverOneClick)
	api("POST /api/import/{id}", s.importLegacy)
	api("POST /api/open", s.open)
	api("GET /api/trend/{id}", s.trend)
	api("GET /api/icons/{game}", func(r *http.Request) (any, error) { return s.icons().status(r.PathValue("game")), nil })
	api("POST /api/icons/{game}/download", func(r *http.Request) (any, error) {
		g := r.PathValue("game")
		if err := s.icons().download(g); err != nil {
			return nil, err
		}
		return s.icons().status(g), nil
	})
	mux.HandleFunc("GET /icons/{game}/{file}", func(w http.ResponseWriter, r *http.Request) { s.icons().serveIcon(w, r) })
	mux.HandleFunc("GET /favicon.ico", func(w http.ResponseWriter, r *http.Request) { w.WriteHeader(http.StatusNoContent) })
	mux.HandleFunc("GET /api/export/{id}", s.exportCSV)
	return mux
}

func (s *server) index(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	w.Header().Set("Cache-Control", "no-store")
	page := strings.Replace(indexHTML, "/*__CHARTS_JS__*/", chartsJS, 1) // 圖表程式內嵌，不另外載入
	fmt.Fprint(w, strings.Replace(page, "__SESSION__", s.secret, 1))
}

// authorized 每次啟動產生隨機 session，防止其他網站對本機 API 發出跨站請求。
func (s *server) authorized(r *http.Request) bool {
	got := r.Header.Get("X-Session")
	if got == "" {
		got = r.URL.Query().Get("s")
	}
	return subtle.ConstantTimeCompare([]byte(got), []byte(s.secret)) == 1
}

func (s *server) guard(h func(*http.Request) (any, error)) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		if !s.authorized(r) {
			http.Error(w, "forbidden", http.StatusForbidden)
			return
		}
		v, err := h(r)
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		if err != nil {
			w.WriteHeader(http.StatusBadRequest)
			json.NewEncoder(w).Encode(map[string]string{"error": err.Error()})
			return
		}
		json.NewEncoder(w).Encode(v)
	}
}

func pathID(r *http.Request) (int64, error) {
	return strconv.ParseInt(r.PathValue("id"), 10, 64)
}

func decode(r *http.Request, v any) error {
	if err := json.NewDecoder(r.Body).Decode(v); err != nil {
		return errors.New("請求格式錯誤")
	}
	return nil
}

func (s *server) listAccounts(*http.Request) (any, error) { return s.store.accounts() }

func (s *server) login(r *http.Request) (any, error) {
	var in struct{ Provider, AccountToken string }
	if err := decode(r, &in); err != nil {
		return nil, err
	}
	if !validProvider(in.Provider) {
		return nil, errors.New("未知的伺服器")
	}
	tok := normalizeAccountToken(in.AccountToken)
	if tok == "" {
		return nil, errors.New("請貼上帳號 token")
	}
	oauth, err := grantOAuth(in.Provider, tok)
	if err != nil {
		return nil, err
	}
	bs, err := bindingList(in.Provider, oauth)
	if err != nil {
		return nil, err
	}
	added := 0
	for _, b := range bs {
		for _, role := range b.Roles {
			if role.RoleID == "" {
				continue
			}
			_, err := s.store.upsertAccount(Account{
				Provider: in.Provider, UID: string(b.UID), RoleID: string(role.RoleID), Nickname: role.Name(),
				ServerID: string(role.ServerID), ServerName: role.ServerName,
			}, tok)
			if err != nil {
				return nil, err
			}
			added++
		}
	}
	if added == 0 {
		return nil, errors.New("這個帳號沒有綁定終末地角色（B 服需先到鷹角使用者中心綁定角色）")
	}
	return s.store.accounts()
}

func (s *server) manual(r *http.Request) (any, error) {
	var in struct{ Provider, ServerID, U8Token string }
	if err := decode(r, &in); err != nil {
		return nil, err
	}
	if !validProvider(in.Provider) {
		return nil, errors.New("未知的伺服器")
	}
	serverID := effectiveServerID(in.Provider, in.ServerID)
	u8 := decodeToken(in.U8Token)
	uid, roles, err := queryRoleList(in.Provider, u8, serverID)
	if err != nil {
		return nil, fmt.Errorf("u8 token 無法識別角色（可能已過期）：%w", err)
	}
	var role Role
	for _, ro := range roles {
		if string(ro.ServerID) == serverID || role.RoleID == "" {
			role = ro
		}
	}
	if role.RoleID == "" {
		return nil, errors.New("找不到此伺服器的角色")
	}
	id, err := s.store.upsertAccount(Account{
		Provider: in.Provider, UID: uid, RoleID: string(role.RoleID), Nickname: role.Name(),
		ServerID: serverID, ServerName: role.ServerName,
	}, "")
	if err != nil {
		return nil, err
	}
	acc, err := s.store.account(id)
	if err != nil {
		return nil, err
	}
	if err := s.sync.start(acc, u8, ""); err != nil {
		return nil, err
	}
	return acc, nil
}

func (s *server) deleteAccount(r *http.Request) (any, error) {
	id, err := pathID(r)
	if err != nil {
		return nil, err
	}
	return map[string]bool{"ok": true}, s.store.deleteAccount(id)
}

func (s *server) forgetToken(r *http.Request) (any, error) {
	id, err := pathID(r)
	if err != nil {
		return nil, err
	}
	return map[string]bool{"ok": true}, s.store.clearToken(id)
}

func (s *server) startSync(r *http.Request) (any, error) {
	id, err := pathID(r)
	if err != nil {
		return nil, err
	}
	var in struct {
		U8Token    string
		DataFolder string
	}
	_ = json.NewDecoder(r.Body).Decode(&in)
	acc, err := s.store.account(id)
	if err != nil {
		return nil, err
	}
	if g := gameOf(acc.Game); g == nil || !g.CanSync {
		return nil, fmt.Errorf("%s帳號目前不支援同步", acc.Game)
	}
	return s.sync.status(), s.sync.start(acc, in.U8Token, in.DataFolder)
}

func (s *server) stats(r *http.Request) (any, error) {
	id, err := pathID(r)
	if err != nil {
		return nil, err
	}
	recs, err := s.store.pulls(id, "")
	if err != nil {
		return nil, err
	}
	stats := computeStats(recs)
	attachRatings(stats, silverFeaturedStats(recs))
	attachPlayers(stats)
	return stats, nil
}

func (s *server) trend(r *http.Request) (any, error) {
	id, err := pathID(r)
	if err != nil {
		return nil, err
	}
	recs, err := s.store.pulls(id, "")
	if err != nil {
		return nil, err
	}
	return computeTrend(recs), nil
}

func (s *server) records(r *http.Request) (any, error) {
	id, err := pathID(r)
	if err != nil {
		return nil, err
	}
	recs, err := s.store.pulls(id, r.URL.Query().Get("kind"))
	if err != nil {
		return nil, err
	}
	type row struct {
		Kind     string `json:"kind"`
		PoolType string `json:"poolType"`
		PoolName string `json:"poolName"`
		Name     string `json:"name"`
		ItemID   string `json:"itemId,omitempty"`
		Rarity   int    `json:"rarity"`
		IsFree   bool   `json:"isFree"`
		IsNew    bool   `json:"isNew"`
		Gift     bool   `json:"gift"`
		GachaTs  string `json:"gachaTs"`
		SeqID    string `json:"seqId"`
	}
	out := make([]row, 0, len(recs))
	// 新到舊
	for i := len(recs) - 1; i >= 0; i-- {
		x := recs[i]
		out = append(out, row{x.Kind, x.PoolType, x.PoolName, x.ItemName, x.ItemID, x.Rarity, x.IsFree, x.IsNew, x.Gift, x.GachaTs, x.SeqID})
	}
	return out, nil
}

func (s *server) exportCSV(w http.ResponseWriter, r *http.Request) {
	if !s.authorized(r) {
		http.Error(w, "forbidden", http.StatusForbidden)
		return
	}
	id, err := pathID(r)
	if err != nil {
		http.Error(w, err.Error(), http.StatusBadRequest)
		return
	}
	recs, err := s.store.pulls(id, "")
	if err != nil {
		http.Error(w, err.Error(), http.StatusInternalServerError)
		return
	}
	w.Header().Set("Content-Type", "text/csv; charset=utf-8")
	w.Header().Set("Content-Disposition", fmt.Sprintf(`attachment; filename="endfield_gacha_%d.csv"`, id))
	w.Write([]byte("\xEF\xBB\xBF")) // BOM，讓 Excel 正確顯示中文
	cw := csv.NewWriter(w)
	cw.Write([]string{"類型", "卡池類型", "卡池", "名稱", "星級", "免費", "新獲得", "贈禮", "時間戳(ms)", "seqId"})
	for _, x := range recs {
		pt := poolTypeName(x.Game, x.PoolType)
		rank := strconv.Itoa(x.Rarity)
		if x.Game == gameSilver && x.Rarity == 0 {
			rank = gameOf(gameSilver).Tiers[0].Label
		}
		cw.Write([]string{x.Kind, pt, x.PoolName, x.ItemName, rank,
			strconv.FormatBool(x.IsFree), strconv.FormatBool(x.IsNew), strconv.FormatBool(x.Gift), x.GachaTs, x.SeqID})
	}
	cw.Flush()
}

// legacyCandidates 尋找舊版 Tauri 程式的資料庫位置。
func (s *server) legacyCandidates(*http.Request) (any, error) {
	cands := []string{
		filepath.Join(s.baseDir, "data", "endfield_gacha.db"),
		filepath.Join(s.baseDir, "..", "endfield-gacha-tauri", "src-tauri", "target", "release", "data", "endfield_gacha.db"),
		filepath.Join(s.baseDir, "..", "endfield-gacha-tauri", "src-tauri", "target", "debug", "data", "endfield_gacha.db"),
	}
	found := []string{}
	for _, c := range cands {
		if st, err := os.Stat(c); err == nil && !st.IsDir() {
			found = append(found, filepath.Clean(c))
		}
	}
	return found, nil
}

func (s *server) importLegacy(r *http.Request) (any, error) {
	id, err := pathID(r)
	if err != nil {
		return nil, err
	}
	var in struct{ Path string }
	if err := decode(r, &in); err != nil {
		return nil, err
	}
	acc, err := s.store.account(id)
	if err != nil {
		return nil, err
	}
	if err := requireEndfield(acc, "匯入舊 Tauri 資料庫"); err != nil {
		return nil, err
	}
	n, err := s.store.importLegacy(id, strings.Trim(strings.TrimSpace(in.Path), `"`))
	return map[string]int{"added": n}, err
}

// requireEndfield 擋下非終末地帳號，避免對它們呼叫終末地 API 或匯入終末地資料。
func requireEndfield(a Account, what string) error {
	if a.Game != "" && a.Game != gameEndfield {
		name := a.Game
		if g := gameOf(a.Game); g != nil {
			name = g.Name
		}
		return fmt.Errorf("%s帳號目前不支援%s（此功能只適用於終末地帳號）", name, what)
	}
	return nil
}

func cleanPath(p string) string { return strings.Trim(strings.TrimSpace(p), `"`) }

func (s *server) importHoyo(r *http.Request) (any, error) {
	var in struct{ Path string }
	if err := decode(r, &in); err != nil {
		return nil, err
	}
	return s.store.importHoyoDB(cleanPath(in.Path))
}

func (s *server) importUIGF(r *http.Request) (any, error) {
	var in struct{ Path string }
	if err := decode(r, &in); err != nil {
		return nil, err
	}
	if cleanPath(in.Path) == "" {
		return nil, errors.New("請提供 UIGF 檔案路徑")
	}
	return s.store.importUIGF(cleanPath(in.Path))
}

// open 用預設瀏覽器開啟登入頁或 token 頁（只允許固定網址）。
func (s *server) open(r *http.Request) (any, error) {
	var in struct{ Provider, Which string }
	if err := decode(r, &in); err != nil {
		return nil, err
	}
	if !validProvider(in.Provider) {
		return nil, errors.New("未知的伺服器")
	}
	u := loginURL(in.Provider)
	if in.Which == "token" {
		u = tokenURL(in.Provider)
	}
	return map[string]string{"url": u}, openBrowser(u)
}

func openBrowser(u string) error {
	return exec.Command("rundll32", "url.dll,FileProtocolHandler", u).Start()
}
