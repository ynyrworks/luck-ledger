package main

// 絕區零與崩壞：星穹鐵道的原生同步：從遊戲 webCaches 磁碟快取找出抽卡紀錄網址，
// 以 end_id 分頁呼叫 getGachaLog 增量同步到 records。
//
// 移植自 HoYo.Gacha（https://github.com/lgou2w/HoYo.Gacha，提交 f4ba50817a098eec6295a0ed2c4006f9e4b6017f）：
//   crates/url_finder/src/{dirty,parse,lib}.rs、crates/url_scraper/src/{requester,scraper,types}.rs、
//   tauri/src/business/{gacha_url,gacha_fetcher,data_folder}.rs。
// 原始碼採 MIT / Apache-2.0 授權，聲明見 third_party/hoyo-gacha/。
//
// 安全規則（與原版的差異）：
//   - 快取內容不可信：只接受 https 且主機在 .mihoyo.com / .hoyoverse.com 底下的網址，其餘丟棄；
//     實際請求的主機來自程式內建的各遊戲端點表，只從快取網址取「網址參數」。
//   - authkey 與含 authkey 的網址只存在記憶體：不寫入資料庫、紀錄、暫存檔或錯誤訊息，錯誤一律遮蔽。
//   - 只增量新增（INSERT OR IGNORE）；不採用原版「全量清除重疊區間」的做法，絕不刪除或更新本機紀錄。

import (
	"bufio"
	"encoding/json"
	"errors"
	"fmt"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"time"
)

// ErrAuthkeyExpired 表示快取中的抽卡網址（authkey）已過期或無效。
var ErrAuthkeyExpired = errors.New("抽卡紀錄網址已過期，請在遊戲內開啟一次抽卡紀錄頁後重試")

// errUIDMismatch 表示伺服器回傳的紀錄 uid 與帳號不符。
var errUIDMismatch = errors.New("抽卡紀錄網址對應的 uid 與此帳號不符，已中止且未寫入任何資料；請確認遊戲內登入的是這個帳號")

const (
	authAppWebviewGacha = "webview_gacha"
	hoyoPageSize        = 20
	hoyoPageSleepEvery  = 5
	hoyoPageSleep       = 500 * time.Millisecond
	hoyoMaxPages        = 5000 // 防止異常回應造成無窮迴圈
	hoyoMaxTryURLs      = 5    // 最多嘗試幾個快取網址
	maxCacheURLs        = 200
)

// hoyoBaseOverride 僅供測試：非空時取代端點的「協定 + 主機」。正式程式永遠為空。
var hoyoBaseOverride string

// hoyoEndpoint 回傳該遊戲與伺服器類別（cn / global）的抽卡 API 網址；ld 為星鐵聯動池專用 API。
func hoyoEndpoint(game, region string, ld bool) (string, bool) {
	hosts := map[string]map[string]string{
		gameHSR: {"cn": "public-operation-hkrpg.mihoyo.com", "global": "public-operation-hkrpg-sg.hoyoverse.com"},
		gameZZZ: {"cn": "public-operation-nap.mihoyo.com", "global": "public-operation-nap-sg.hoyoverse.com"},
	}
	h, ok := hosts[game][region]
	if !ok {
		return "", false
	}
	if ld && game != gameHSR {
		return "", false
	}
	path := "/common/gacha_record/api/getGachaLog"
	if game == gameHSR {
		path = "/common/hkrpg_gacha_record/api/getGachaLog"
		if ld {
			path = "/common/hkrpg_gacha_record/api/getLdGachaLog"
		}
	}
	base := "https://" + h
	if hoyoBaseOverride != "" {
		base = strings.TrimRight(hoyoBaseOverride, "/")
	}
	return base + path, true
}

// hoyoURL 為從快取網址取出並驗證過的參數（不含主機與路徑）。
type hoyoURL struct {
	Authkey    string
	SignType   string
	AuthkeyVer string
	GameBiz    string
	Region     string
	Lang       string
	GachaType  string // 該遊戲的 gacha_type 參數（可空）
	InitType   string // 該遊戲的初始類型參數（可空）
	Zone       string // cn / global
	Created    int64  // 快取建立時間（Unix 秒）
}

var (
	reParamSafe = regexp.MustCompile(`^[A-Za-z0-9_.\-]{1,64}$`)
	reNumeric   = regexp.MustCompile(`^[0-9]{1,6}$`)
)

// hostAllowed 只接受 .mihoyo.com / .hoyoverse.com 的子網域。
func hostAllowed(host string) bool {
	host = strings.ToLower(host)
	for _, suf := range []string{".mihoyo.com", ".hoyoverse.com"} {
		if strings.HasSuffix(host, suf) && len(host) > len(suf) && !strings.HasPrefix(host, ".") {
			return true
		}
	}
	return false
}

// parseHoyoURL 驗證快取 key 是否為該遊戲的 webview 抽卡網址；不合格回傳 false（呼叫端應直接丟棄）。
func parseHoyoURL(game, raw string, created int64) (hoyoURL, bool) {
	var z hoyoURL
	// 快取 key 形如 "1/0/https://foo.bar/path?query"，去掉 "http" 之前的前綴
	if i := strings.Index(raw, "http"); i >= 0 {
		raw = raw[i:]
	}
	if !strings.HasPrefix(raw, "https://") {
		return z, false
	}
	u, err := url.Parse(raw)
	if err != nil || u.Scheme != "https" || u.User != nil || !hostAllowed(u.Hostname()) {
		return z, false
	}
	q, err := url.ParseQuery(u.RawQuery)
	if err != nil {
		return z, false
	}
	if q.Get("auth_appid") != authAppWebviewGacha {
		return z, false
	}
	z.Authkey = q.Get("authkey")
	if z.Authkey == "" || len(z.Authkey) > 4096 {
		return z, false
	}
	z.SignType, z.AuthkeyVer = q.Get("sign_type"), q.Get("authkey_ver")
	z.GameBiz, z.Region, z.Lang = q.Get("game_biz"), q.Get("region"), q.Get("lang")
	for _, v := range []string{z.SignType, z.AuthkeyVer, z.GameBiz, z.Region, z.Lang} {
		if !reParamSafe.MatchString(v) {
			return z, false
		}
	}
	prefix, typeName, initName := "", "", ""
	switch game {
	case gameHSR:
		prefix, typeName, initName = "hkrpg_", "gacha_type", "default_gacha_type"
	case gameZZZ:
		prefix, typeName, initName = "nap_", "real_gacha_type", "init_log_gacha_base_type"
	default:
		return z, false
	}
	if !strings.HasPrefix(z.GameBiz, prefix) {
		return z, false
	}
	switch strings.TrimPrefix(z.GameBiz, prefix) {
	case "cn":
		z.Zone = "cn"
	case "global":
		z.Zone = "global"
	default:
		return z, false
	}
	if v := q.Get(typeName); reNumeric.MatchString(v) {
		z.GachaType = v
	}
	if v := q.Get(initName); reNumeric.MatchString(v) {
		z.InitType = v
	}
	z.Created = created
	return z, true
}

// ---- 快取定位與網址收集 ----

var reCacheVersion = regexp.MustCompile(`^(\d+)\.(\d+)\.(\d+)(?:\.(\d+))?$`)

// latestWebCaches 在 webCaches 資料夾下挑最新版本，回傳 <版本>/Cache/Cache_Data。
func latestWebCaches(webCaches string) (string, error) {
	ents, err := os.ReadDir(webCaches)
	if err != nil {
		return "", fmt.Errorf("無法讀取 webCaches 資料夾：%v", simplifyOSErr(err))
	}
	type ver struct {
		n    [4]int
		name string
	}
	var vs []ver
	for _, e := range ents {
		m := reCacheVersion.FindStringSubmatch(e.Name())
		if m == nil || !e.IsDir() {
			continue
		}
		var v ver
		v.name = e.Name()
		ok := true
		for i := 1; i <= 4; i++ {
			if m[i] == "" {
				v.n[i-1] = -1
				continue
			}
			n, err := strconv.Atoi(m[i])
			if err != nil || n > 65535 {
				ok = false
				break
			}
			v.n[i-1] = n
		}
		if ok {
			vs = append(vs, v)
		}
	}
	if len(vs) == 0 {
		return "", errors.New("webCaches 底下找不到有效的版本資料夾")
	}
	sort.Slice(vs, func(i, j int) bool {
		for k := 0; k < 4; k++ {
			if vs[i].n[k] != vs[j].n[k] {
				return vs[i].n[k] < vs[j].n[k]
			}
		}
		return false
	})
	return filepath.Join(webCaches, vs[len(vs)-1].name, "Cache", "Cache_Data"), nil
}

// resolveCacheDir 由使用者給的資料夾找出 Cache_Data。
// 接受遊戲的 *_Data 資料夾、遊戲根目錄、webCaches 或 Cache_Data 本身。
func resolveCacheDir(folder string) (string, error) {
	folder = filepath.Clean(folder)
	st, err := os.Stat(folder)
	if err != nil || !st.IsDir() {
		return "", fmt.Errorf("找不到遊戲資料夾：%s", folder)
	}
	if _, err := os.Stat(filepath.Join(folder, "index")); err == nil {
		return folder, nil // 本身就是 Cache_Data
	}
	cands := []string{filepath.Join(folder, "webCaches")}
	if strings.EqualFold(filepath.Base(folder), "webCaches") {
		cands = append([]string{folder}, cands...)
	}
	if subs, err := os.ReadDir(folder); err == nil {
		for _, s := range subs {
			if s.IsDir() && strings.HasSuffix(strings.ToLower(s.Name()), "_data") {
				cands = append(cands, filepath.Join(folder, s.Name(), "webCaches"))
			}
		}
	}
	for _, c := range cands {
		if st, err := os.Stat(c); err == nil && st.IsDir() {
			return latestWebCaches(c)
		}
	}
	return "", fmt.Errorf("在 %s 底下找不到 webCaches，請確認填的是遊戲的 *_Data 資料夾", folder)
}

// cacheScanStats 為掃描統計（只有數量，不含網址內容）。
type cacheScanStats struct {
	Entries int // 快取長 key 的 entry 數
	Passed  int // 通過白名單與參數驗證的網址數
}

// findHoyoURLs 從遊戲資料夾找出該遊戲的抽卡網址，依建立時間由新到舊。
func findHoyoURLs(game, folder string) ([]hoyoURL, cacheScanStats, error) {
	var stats cacheScanStats
	dir, err := resolveCacheDir(folder)
	if err != nil {
		return nil, stats, err
	}
	keys, err := listCacheKeys(dir, true)
	if err != nil {
		return nil, stats, fmt.Errorf("讀取遊戲快取失敗：%w", err)
	}
	stats.Entries = len(keys)
	var out []hoyoURL
	for _, k := range keys {
		if u, ok := parseHoyoURL(game, k.Key, k.Timestamp); ok {
			out = append(out, u)
		}
	}
	sort.SliceStable(out, func(i, j int) bool { return out[i].Created > out[j].Created })
	if len(out) > maxCacheURLs {
		out = out[:maxCacheURLs]
	}
	stats.Passed = len(out)
	return out, stats, nil
}

// ---- 遊戲資料夾定位（data_folder.rs） ----

// localLowDir 回傳 %USERPROFILE%\AppData\LocalLow；測試可替換。
var localLowDir = func() string {
	return filepath.Join(os.Getenv("USERPROFILE"), "AppData", "LocalLow")
}

// locateGameDataFolder 讀 Unity 的 Player.log，找出遊戲的 *_Data 資料夾。
func locateGameDataFolder(game string) (string, error) {
	keyword, bin := "", ""
	switch game {
	case gameHSR:
		keyword, bin = "StarRail_Data", "StarRail.exe"
	case gameZZZ:
		keyword, bin = "ZenlessZoneZero_Data", "ZenlessZoneZero.exe"
	default:
		return "", errors.New("此遊戲不支援定位資料夾")
	}
	root := localLowDir()
	var logs []string
	for _, company := range []string{"miHoYo", "Cognosphere"} {
		subs, err := os.ReadDir(filepath.Join(root, company))
		if err != nil {
			continue
		}
		for _, s := range subs {
			if !s.IsDir() {
				continue
			}
			for _, name := range []string{"Player.log", "Player-prev.log"} {
				p := filepath.Join(root, company, s.Name(), name)
				if st, err := os.Stat(p); err == nil && !st.IsDir() {
					logs = append(logs, p)
				}
			}
		}
	}
	if len(logs) == 0 {
		return "", errors.New("找不到遊戲的 Player.log")
	}
	for _, lp := range logs {
		if f := scanPlayerLog(lp, keyword, bin); f != "" {
			return f, nil
		}
	}
	return "", errors.New("Player.log 中沒有這款遊戲的安裝位置")
}

// scanPlayerLog 在 log 中找含 keyword 的行，取出 "X:/…/keyword" 並確認上層有遊戲主程式。
func scanPlayerLog(path, keyword, bin string) string {
	f, err := os.Open(path)
	if err != nil {
		return ""
	}
	defer f.Close()
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 64*1024), 1<<20)
	for sc.Scan() {
		line := sc.Text()
		end := strings.Index(line, keyword)
		if end < 0 {
			continue
		}
		end += len(keyword)
		colon := strings.LastIndex(line[:end], ":")
		if colon < 1 {
			continue
		}
		cand := filepath.FromSlash(line[colon-1 : end])
		if st, err := os.Stat(filepath.Join(filepath.Dir(cand), bin)); err == nil && !st.IsDir() {
			return cand
		}
	}
	return ""
}

// ---- 請求與分頁（requester.rs、scraper.rs） ----

type hoyoResp struct {
	Retcode int    `json:"retcode"`
	Message string `json:"message"`
	Data    *struct {
		List []json.RawMessage `json:"list"`
	} `json:"data"`
}

type hoyoItem struct {
	UID       flex `json:"uid"`
	ID        flex `json:"id"`
	GachaID   flex `json:"gacha_id"`
	GachaType flex `json:"gacha_type"`
	ItemID    flex `json:"item_id"`
	Count     flex `json:"count"`
	Time      flex `json:"time"`
	Name      flex `json:"name"`
	ItemType  flex `json:"item_type"`
	RankType  flex `json:"rank_type"`
	Lang      flex `json:"lang"`
}

// classifyHoyo 依回應判斷結果：-101 / authkey → 過期（不重試）；-110 → 頻繁（重試）；其他錯誤碼不重試。
func classifyHoyo(status int, body []byte) error {
	if status >= 500 {
		return fmt.Errorf("HTTP %d", status)
	}
	var r hoyoResp
	if err := json.Unmarshal(body, &r); err != nil {
		return permanent(fmt.Errorf("伺服器回應格式錯誤（HTTP %d）", status))
	}
	if r.Retcode == 0 {
		return nil
	}
	m := strings.ToLower(r.Message)
	switch {
	case r.Retcode == -101 || strings.Contains(m, "authkey") || strings.Contains(m, "auth key"):
		return permanent(ErrAuthkeyExpired)
	case r.Retcode == -110 || strings.Contains(m, "frequently"):
		return ErrTooFrequent
	}
	return permanent(fmt.Errorf("伺服器回應錯誤（retcode %d）：%s", r.Retcode, r.Message))
}

// hoyoFetchPage 取一頁；回傳原始項目。
func hoyoFetchPage(game string, u hoyoURL, ld bool, gachaType, endID string) ([]json.RawMessage, error) {
	ep, ok := hoyoEndpoint(game, u.Zone, ld)
	if !ok {
		return nil, errors.New("此遊戲或伺服器不支援這個抽卡 API")
	}
	typeName := "gacha_type"
	initName := "default_gacha_type"
	if game == gameZZZ {
		typeName, initName = "real_gacha_type", "init_log_gacha_base_type"
	}
	q := url.Values{}
	q.Set("sign_type", u.SignType)
	q.Set("authkey_ver", u.AuthkeyVer)
	q.Set("authkey", u.Authkey)
	q.Set("game_biz", u.GameBiz)
	q.Set("region", u.Region)
	q.Set("lang", u.Lang)
	q.Set("auth_appid", authAppWebviewGacha)
	q.Set(typeName, gachaType)
	if u.InitType != "" {
		q.Set(initName, u.InitType)
	}
	q.Set("end_id", endID)
	q.Set("size", strconv.Itoa(hoyoPageSize))
	_, body, err := doRequest("GET", ep+"?"+q.Encode(), nil, map[string]string{"Accept": "application/json"},
		classifyHoyo, u.Authkey)
	if err != nil {
		return nil, err
	}
	var r hoyoResp
	if err := json.Unmarshal(body, &r); err != nil {
		return nil, errors.New("伺服器回應格式錯誤")
	}
	if r.Data == nil {
		return nil, nil
	}
	return r.Data.List, nil
}

// regionOffset 依 region 參數推測紀錄時間所用的時區（UTC 偏移秒）：美服 -5、歐服 +1，其餘 +8。
func regionOffset(region string) int {
	r := strings.ToLower(region)
	switch {
	case strings.Contains(r, "usa") || strings.HasSuffix(r, "_us"):
		return -5 * 3600
	case strings.Contains(r, "eur") || strings.HasSuffix(r, "_eu"):
		return 3600
	}
	return 8 * 3600
}

// toImportRow 把 API 項目換成通用列；raw 為伺服器回傳的單筆 JSON（已遮蔽 authkey）。
func toImportRow(game, uid string, it hoyoItem, raw string, offset int) (importRow, error) {
	rank, err := strconv.Atoi(string(it.RankType))
	if err != nil {
		return importRow{}, fmt.Errorf("紀錄 %s 的 rank_type 不是整數", it.ID)
	}
	cnt := 1
	if it.Count != "" {
		if cnt, err = strconv.Atoi(string(it.Count)); err != nil {
			return importRow{}, fmt.Errorf("紀錄 %s 的 count 不是整數", it.ID)
		}
	}
	timeRaw, ms := string(it.Time), int64(0)
	if it.Time != "" {
		loc := time.FixedZone("hoyo", offset)
		t, err := time.ParseInLocation("2006-01-02 15:04:05", string(it.Time), loc)
		if err != nil {
			return importRow{}, fmt.Errorf("紀錄 %s 的 time 格式錯誤", it.ID)
		}
		ms = t.UnixMilli()
		timeRaw = t.Format(time.RFC3339) // 與 HoYo.Gacha 匯入的格式一致
	}
	return importRow{Game: game, UID: uid, NativeType: string(it.GachaType), PoolID: string(it.GachaID),
		RecordID: string(it.ID), ItemID: string(it.ItemID), Name: string(it.Name), ItemType: string(it.ItemType),
		Lang: string(it.Lang), TimeRaw: timeRaw, TimeMs: ms, Rank: rank, Count: cnt, Raw: raw}, nil
}

// hoyoFetchType 抓取一個 gacha_type；碰到本機已有的 id 就停止。
// 回傳到目前為止抓到的新列（即使失敗也回傳）、是否看到非空頁（驗證了 uid）。
// uid 不符時回傳 errUIDMismatch 且不回傳任何列。
func hoyoFetchType(game string, u hoyoURL, uid string, ld bool, gachaType string, known map[string]bool,
	progress func(page int)) (rows []importRow, seen bool, err error) {

	endID := "0"
	offset := regionOffset(u.Region)
	for page := 0; ; {
		if page > 1 && page%hoyoPageSleepEvery == 0 {
			sleepFn(hoyoPageSleep)
		}
		page++
		if page > hoyoMaxPages {
			return rows, seen, errors.New("分頁數超過上限，已中止")
		}
		if progress != nil {
			progress(page)
		}
		list, err := hoyoFetchPage(game, u, ld, gachaType, endID)
		if err != nil {
			return rows, seen, err
		}
		if len(list) == 0 {
			return rows, seen, nil
		}
		var last string
		stop := false
		for _, rawItem := range list {
			var it hoyoItem
			if err := json.Unmarshal(rawItem, &it); err != nil {
				return rows, seen, errors.New("伺服器回傳的紀錄格式錯誤")
			}
			if it.ID == "" {
				return rows, seen, errors.New("伺服器回傳的紀錄缺少 id")
			}
			if string(it.UID) != uid {
				return nil, seen, errUIDMismatch
			}
			seen = true
			last = string(it.ID)
			if known[last] {
				stop = true
				break
			}
			row, err := toImportRow(game, uid, it, redact(string(rawItem), u.Authkey), offset)
			if err != nil {
				return rows, seen, err
			}
			rows = append(rows, row)
		}
		if stop {
			return rows, seen, nil
		}
		if last == endID {
			return rows, seen, errors.New("伺服器分頁沒有前進，已中止")
		}
		endID = last
	}
}

// insertSyncRows 把列以 INSERT OR IGNORE 寫入指定帳號（只新增，不更新、不刪除）。
func (s *Store) insertSyncRows(accID int64, game string, rows []importRow, source string) (int, error) {
	tx, err := s.db.Begin()
	if err != nil {
		return 0, err
	}
	defer tx.Rollback()
	st, err := tx.Prepare(`INSERT OR IGNORE INTO records
		(account_id, category, native_type, pool_id, record_id, item_id, item_name, item_type,
		 rank_raw, tier, count, time_ms, time_raw, lang, source, raw_json)
		VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`)
	if err != nil {
		return 0, err
	}
	defer st.Close()
	g := gameOf(game)
	n := 0
	for _, r := range rows {
		cat := r.NativeType
		if c, ok := g.category(r.NativeType); ok {
			cat = c.Category
		}
		res, err := st.Exec(accID, cat, r.NativeType, r.PoolID, r.RecordID, r.ItemID, r.Name, r.ItemType,
			r.Rank, g.tierOfRank(r.Rank), r.Count, r.TimeMs, r.TimeRaw, r.Lang, source, r.Raw)
		if err != nil {
			return 0, err
		}
		if c, _ := res.RowsAffected(); c > 0 {
			n++
		}
	}
	return n, tx.Commit()
}

// hoyoTypes 回傳該遊戲要同步的 native_type（依登記表顯示順序）與哪些走聯動 API。
func hoyoTypes(game string) []string {
	g := gameOf(game)
	if g == nil {
		return nil
	}
	nts := make([]string, 0, len(g.Categories))
	for nt := range g.Categories {
		nts = append(nts, nt)
	}
	sort.Slice(nts, func(i, j int) bool {
		a, b := g.Categories[nts[i]], g.Categories[nts[j]]
		if a.Order != b.Order {
			return a.Order < b.Order
		}
		return nts[i] < nts[j]
	})
	return nts
}

// isLdType 星鐵聯動池（21、22）走 getLdGachaLog。
func isLdType(game, nt string) bool { return game == gameHSR && (nt == "21" || nt == "22") }

// syncOneURL 用單一快取網址同步所有類型。verified 表示已看到非空回應並通過 uid 驗證。
func (s *syncer) syncOneURL(acc Account, game, uid string, u hoyoURL) (total int, verified bool, err error) {
	for _, nt := range hoyoTypes(game) {
		label := poolTypeName(game, nt)
		known, kerr := s.store.knownSeqs(acc.ID, "", nt)
		if kerr != nil {
			return total, verified, kerr
		}
		rows, seen, ferr := hoyoFetchType(game, u, uid, isLdType(game, nt), nt, known,
			func(page int) { s.stage("同步 %s：第 %d 頁（已新增 %d 筆）", label, page, total) })
		if seen {
			verified = true
		}
		if errors.Is(ferr, errUIDMismatch) {
			return total, verified, ferr
		}
		// 即使中途失敗，已抓到的資料仍先存下
		n, ierr := s.store.insertSyncRows(acc.ID, game, rows, "api")
		total += n
		s.set(func(st *SyncStatus) { st.Added = total })
		if ierr != nil {
			return total, verified, ierr
		}
		if errors.Is(ferr, ErrAuthkeyExpired) {
			return total, verified, ferr
		}
		if ferr != nil {
			s.warn("%s 同步失敗：%v", label, ferr)
		}
	}
	return total, verified, nil
}

// resolveFolder 決定遊戲資料夾：有帶就存；沒帶用已存值；再沒有就由 Player.log 定位。
func (s *syncer) resolveFolder(acc Account, given string) (string, error) {
	given = cleanPath(given)
	if given != "" {
		st, err := os.Stat(given)
		if err != nil || !st.IsDir() {
			return "", fmt.Errorf("找不到遊戲資料夾：%s", given)
		}
		if err := s.store.setAccountExtra(acc.ID, "dataFolder", given); err != nil {
			return "", err
		}
		return given, nil
	}
	if saved, err := s.store.accountExtra(acc.ID, "dataFolder"); err != nil {
		return "", err
	} else if saved != "" {
		return saved, nil
	}
	f, err := locateGameDataFolder(acc.Game)
	if err != nil {
		return "", fmt.Errorf("無法自動找到遊戲資料夾（%v），請在同步時填入遊戲的 *_Data 資料夾，例如 …\\StarRail_Data", err)
	}
	return f, nil
}

// runHoyo 為絕區零 / 星鐵的同步流程。
func (s *syncer) runHoyo(acc Account, folder string) (int, error) {
	game := acc.Game
	uid := strings.TrimSpace(acc.UID)
	if uid == "" {
		uid = strings.TrimSpace(acc.RoleID)
	}
	if uid == "" {
		return 0, errors.New("此帳號沒有 uid，無法驗證抽卡紀錄")
	}
	s.stage("尋找遊戲資料夾…")
	folder, err := s.resolveFolder(acc, folder)
	if err != nil {
		return 0, err
	}
	s.stage("讀取遊戲快取…")
	urls, _, err := findHoyoURLs(game, folder)
	if err != nil {
		return 0, err
	}
	if len(urls) == 0 {
		return 0, errors.New("遊戲快取裡找不到抽卡紀錄網址，請在遊戲內開啟一次抽卡紀錄頁後重試")
	}
	if len(urls) > hoyoMaxTryURLs {
		urls = urls[:hoyoMaxTryURLs]
	}
	expired, empty := false, false
	for _, u := range urls {
		total, verified, err := s.syncOneURL(acc, game, uid, u)
		switch {
		case errors.Is(err, ErrAuthkeyExpired) && !verified:
			expired = true // 這個網址已失效，改試較舊的
			continue
		case err != nil:
			return total, err
		case !verified:
			empty = true // 空結果不算驗證通過，改試下一個網址
			continue
		}
		_ = s.store.touchSync(acc.ID)
		return total, nil
	}
	if expired {
		return 0, ErrAuthkeyExpired
	}
	if empty {
		return 0, errors.New("快取中的抽卡網址都沒有回傳紀錄，無法確認帳號；請在遊戲內開啟一次抽卡紀錄頁後重試")
	}
	return 0, ErrAuthkeyExpired
}
