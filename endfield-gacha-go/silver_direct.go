package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log"
	"net/http"
	"net/url"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"time"
)

// 只接收玩家主動提供的分池讀取權，不讀遊戲、瀏覽器、系統剪貼簿或登入檔案。
var silverRegions = map[string]string{"976": "asia", "977": "hmt", "978": "eu", "979": "na"}
var silverPoolIDs = map[string]string{"2001": "limited", "1001": "standard", "3001": "motive", "1002": "smotive", "4001": "debut"}
var silverRole = regexp.MustCompile(`^[0-9]{1,20}$`)
var silverGrant = regexp.MustCompile(`^[a-zA-Z0-9._~+/=%-]+$`)
var silverCodeNum = regexp.MustCompile(`^-?[0-9]{1,10}$`)
var errSilverFormat = errors.New("請貼上完整的 Beta 匯入字串，勿貼網址、登入資料或單獨的憑證")

// silverRateLimitConfig 集中管理白銀之城直讀的請求節流與 HTTP 429 退避參數，方便微調。
type silverRateLimitConfig struct {
	PageDelay     time.Duration // 同卡池相鄰兩頁之間隔（循序、不並發）
	PoolDelay     time.Duration // 相鄰兩卡池之間隔
	MaxRetries429 int           // 單頁遇 HTTP 429 最多自動重試次數
	BackoffBase   time.Duration // 429 指數退避基底（1s, 2s, 4s, 8s, 16s...）
	BackoffMax    time.Duration // 429 單次指數退避上限
	MaxRetryAfter time.Duration // 尊重 Retry-After 標頭時的安全上限
}

var silverRateLimit = silverRateLimitConfig{
	PageDelay:     600 * time.Millisecond,
	PoolDelay:     1500 * time.Millisecond,
	MaxRetries429: 5,
	BackoffBase:   1 * time.Second,
	BackoffMax:    16 * time.Second,
	MaxRetryAfter: 60 * time.Second,
}

// silverNow 與 silverSleep 供測試替換，正式執行使用真實時鐘並支援 ctx 即時取消。
var silverNow = time.Now

var silverSleep = func(ctx context.Context, d time.Duration) error {
	if d <= 0 {
		return ctx.Err()
	}
	timer := time.NewTimer(d)
	defer timer.Stop()
	select {
	case <-ctx.Done():
		return ctx.Err()
	case <-timer.C:
		return nil
	}
}

// parseRetryAfter 解析 HTTP Retry-After（非負整數秒或 HTTP-date），並限制在安全上限內。
func parseRetryAfter(header string, now time.Time, maxWait time.Duration) (time.Duration, bool) {
	s := strings.TrimSpace(header)
	if s == "" {
		return 0, false
	}
	var d time.Duration
	if secs, err := strconv.Atoi(s); err == nil && secs >= 0 {
		d = time.Duration(secs) * time.Second
	} else if t, err := http.ParseTime(s); err == nil {
		d = t.Sub(now)
		if d < 0 {
			d = 0
		}
	} else {
		return 0, false
	}
	if maxWait > 0 && d > maxWait {
		d = maxWait
	}
	return d, true
}

// silverBackoff429 計算第 attempt 次（從 1 起算）HTTP 429 重試前的等待時間；優先尊重正值的 Retry-After。
func silverBackoff429(attempt int, retryAfterHeader string, now time.Time) time.Duration {
	if ra, ok := parseRetryAfter(retryAfterHeader, now, silverRateLimit.MaxRetryAfter); ok && ra > 0 {
		return ra
	}
	if attempt < 1 {
		attempt = 1
	}
	d := silverRateLimit.BackoffBase
	if d <= 0 {
		return 0
	}
	for i := 1; i < attempt; i++ {
		if silverRateLimit.BackoffMax > 0 && d >= silverRateLimit.BackoffMax {
			return silverRateLimit.BackoffMax
		}
		d *= 2
	}
	if silverRateLimit.BackoffMax > 0 && d > silverRateLimit.BackoffMax {
		d = silverRateLimit.BackoffMax
	}
	return d
}

type silverAccess struct {
	uid, region string
	pools       []silverPoolAccess
}
type silverPoolAccess struct {
	pool  string
	value []byte
}

func parseSilverAccess(input []byte, selected string) (silverAccess, error) {
	trimmed := bytes.TrimSpace(bytes.TrimPrefix(input, []byte("\xEF\xBB\xBF")))
	fields := bytes.Split(trimmed, []byte("|"))
	if len(fields) < 3 || len(fields) > 7 || !silverRole.Match(fields[0]) {
		return silverAccess{}, errSilverFormat
	}
	region := silverRegions[string(fields[1])]
	if region == "" {
		return silverAccess{}, errors.New("不支援這個伺服器，未送出請求")
	}
	a := silverAccess{uid: "SP-" + string(fields[1]) + "-" + string(fields[0]), region: region}
	seen := map[string]bool{}
	for _, f := range fields[2:] {
		id, value, ok := bytes.Cut(f, []byte(":"))
		pool := silverPoolIDs[string(id)]
		if !ok || pool == "" || seen[pool] || len(value) > 8192 || !silverGrant.Match(value) {
			return silverAccess{}, errSilverFormat
		}
		seen[pool] = true
		if selected == "" || pool == selected {
			a.pools = append(a.pools, silverPoolAccess{pool, value})
		}
	}
	if len(a.pools) == 0 {
		return silverAccess{}, errors.New("匯入字串未包含所選卡池")
	}
	return a, nil
}

// 零值 Transport 不採用環境代理。不接受外部指定位置、重新導向或 Cookie。
func silverHTTPClient(rt http.RoundTripper) *http.Client {
	if rt == nil {
		rt = &http.Transport{DisableCompression: true, MaxResponseHeaderBytes: 64 << 10, TLSHandshakeTimeout: 10 * time.Second}
	}
	return &http.Client{Transport: rt, Timeout: 20 * time.Second, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
}

var errSilverPage = errors.New("官方回應格式不符，請確認紀錄頁版本")
var errSilverExpired = errors.New("官方未接受紀錄授權，請取得新的完整字串")

// jsonScalarRaw 把 JSON 字串、數字或布林值轉為字串；null、物件或陣列回傳 false。
func jsonScalarRaw(raw json.RawMessage, trim bool) (string, bool) {
	b := bytes.TrimSpace(raw)
	if len(b) == 0 || bytes.Equal(b, []byte("null")) {
		return "", false
	}
	switch b[0] {
	case '"':
		var s string
		if json.Unmarshal(b, &s) != nil {
			return "", false
		}
		s = strings.TrimPrefix(s, "\uFEFF")
		if trim {
			s = strings.TrimSpace(s)
		}
		return s, true
	case '{', '[':
		return "", false
	case 't', 'f':
		var bv bool
		if json.Unmarshal(b, &bv) != nil {
			return "", false
		}
		return strconv.FormatBool(bv), true
	default:
		var n json.Number
		if json.Unmarshal(b, &n) != nil {
			return "", false
		}
		return n.String(), true
	}
}

func buildLowerRawMap(obj map[string]json.RawMessage) map[string]json.RawMessage {
	lower := make(map[string]json.RawMessage, len(obj))
	for k, v := range obj {
		lk := strings.ToLower(k)
		if _, exists := lower[lk]; !exists {
			lower[lk] = v
		}
	}
	return lower
}

func pickRawField(obj, lower map[string]json.RawMessage, keys ...string) (json.RawMessage, bool) {
	for _, k := range keys {
		if v, ok := obj[k]; ok {
			return v, true
		}
		if v, ok := lower[strings.ToLower(k)]; ok {
			return v, true
		}
	}
	return nil, false
}

func pickScalarField(obj, lower map[string]json.RawMessage, trim bool, keys ...string) string {
	for _, k := range keys {
		if v, ok := obj[k]; ok {
			if s, ok := jsonScalarRaw(v, trim); ok && s != "" {
				return s
			}
		}
		if v, ok := lower[strings.ToLower(k)]; ok {
			if s, ok := jsonScalarRaw(v, trim); ok && s != "" {
				return s
			}
		}
	}
	return ""
}

func decodeSilverRawRow(raw json.RawMessage, secret []byte) (silverLog, error) {
	if (len(secret) > 0 && bytes.Contains(raw, secret)) || bytes.Contains(raw, []byte("Bearer ")) {
		return silverLog{}, errSilverPage
	}
	trimmed := bytes.TrimSpace(raw)
	var obj map[string]json.RawMessage
	if len(trimmed) == 0 || trimmed[0] != '{' || json.Unmarshal(trimmed, &obj) != nil {
		return silverLog{NonObject: true, RawKeys: "keys=[<non-object>]"}, nil
	}
	lower := buildLowerRawMap(obj)
	row := silverLog{
		Name:    pickScalarField(obj, lower, true, "item_name", "itemName", "name", "char_name", "charName", "character_name", "weapon_name", "weaponName", "motive_name", "motiveName", "reward_name", "goods_name", "card_name", "title"),
		Pool:    pickScalarField(obj, lower, true, "pool_type_name", "poolTypeName", "pool_name", "poolName", "gacha_type_name", "gachaTypeName", "gacha_name", "gachaName", "banner_name", "bannerName", "pool_type", "poolType", "pool_id", "poolId", "gacha_type", "gachaType"),
		Level:   flex(pickScalarField(obj, lower, true, "level", "level_type", "levelType", "item_level", "itemLevel", "quality_level", "color")),
		Rarity:  flex(pickScalarField(obj, lower, true, "rarity", "rank", "rank_type", "rankType", "star", "stars", "grade", "quality")),
		IsUp:    pickScalarField(obj, lower, true, "is_up", "isUp", "up", "is_featured", "isFeatured", "featured"),
		Date:    flex(pickScalarField(obj, lower, true, "date", "time", "gacha_time", "gachaTime", "create_time", "createTime", "created_at", "createdAt", "draw_time", "drawTime", "pull_time", "pullTime", "obtain_time", "obtainTime", "timestamp", "ts", "gacha_ts", "gachaTs", "datetime", "log_time", "logTime")),
		SeqID:   pickScalarField(obj, lower, true, "seq_id", "seqId", "log_id", "logId", "record_id", "recordId", "pull_id", "pullId", "id"),
		RawKeys: safeJSONKeys(obj, secret),
	}
	// 若官方或變體將物品資訊包在巢狀 item 物件內，補讀名稱與星級。
	if row.Name == "" || (row.Level == "" && row.Rarity == "") {
		if nestedRaw, ok := pickRawField(obj, lower, "item", "reward", "goods"); ok {
			var nested map[string]json.RawMessage
			if json.Unmarshal(nestedRaw, &nested) == nil && len(nested) > 0 {
				nl := buildLowerRawMap(nested)
				if row.Name == "" {
					row.Name = pickScalarField(nested, nl, true, "item_name", "itemName", "name", "title")
				}
				if row.Level == "" {
					row.Level = flex(pickScalarField(nested, nl, true, "level", "level_type", "levelType"))
				}
				if row.Rarity == "" {
					row.Rarity = flex(pickScalarField(nested, nl, true, "rarity", "rank", "star", "stars", "grade", "quality"))
				}
			}
		}
	}
	return row, nil
}

func extractSilverRawRows(obj, lower map[string]json.RawMessage) ([]json.RawMessage, bool) {
	rowKeys := []string{"log_data", "list", "records", "items", "rows", "gacha_log", "data"}
	foundEmpty := false
	for _, key := range rowKeys {
		raw, ok := pickRawField(obj, lower, key)
		if !ok {
			continue
		}
		b := bytes.TrimSpace(raw)
		if len(b) == 0 || bytes.Equal(b, []byte("null")) {
			foundEmpty = true
			continue
		}
		if b[0] != '[' {
			continue
		}
		var arr []json.RawMessage
		if json.Unmarshal(b, &arr) != nil {
			continue
		}
		if len(arr) > 0 {
			return arr, true
		}
		foundEmpty = true
	}
	if foundEmpty {
		return []json.RawMessage{}, true
	}
	return nil, false
}

func fetchSilverPage(ctx context.Context, client *http.Client, region string, access silverPoolAccess, n int, cursor string, progress *silverProgress) (silverPage, string, error) {
	maxRetries := silverRateLimit.MaxRetries429
	if maxRetries < 0 {
		maxRetries = 0
	}
	for attempt := 0; ; attempt++ {
		page, next, retryAfter, is429, err := fetchSilverPageOnce(ctx, client, region, access, n, cursor, progress)
		if !is429 {
			return page, next, err
		}
		if attempt >= maxRetries {
			return page, "", fmt.Errorf("官方限制查詢頻率（HTTP 429，已自動重試 %d 次仍受限），請稍後重試此池", maxRetries)
		}
		progress.retries++
		wait := silverBackoff429(attempt+1, retryAfter, silverNow())
		if err := silverSleep(ctx, wait); err != nil {
			return page, "", errors.New("查詢中止")
		}
	}
}

func fetchSilverPageOnce(ctx context.Context, client *http.Client, region string, access silverPoolAccess, n int, cursor string, progress *silverProgress) (silverPage, string, string, bool, error) {
	var page silverPage
	q := url.Values{"page": {strconv.Itoa(n)}, "cursor": {cursor}, "t": {strconv.FormatInt(silverNow().UnixMilli(), 10)}}
	endpoint := url.URL{Scheme: "https", Host: "pd-release-" + region + "-gacha.silverpalacegame.com", Path: "/server/index.php/gacha/get_list", RawQuery: q.Encode()}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, endpoint.String(), nil)
	if err != nil {
		return page, "", "", false, errSilverPage
	}
	req.Header.Set("Authorization", "Bearer "+string(access.value))
	resp, err := client.Do(req)
	if err != nil {
		if ctx.Err() != nil {
			return page, "", "", false, errors.New("查詢中止")
		}
		return page, "", "", false, errors.New("無法連線官方紀錄服務或已逾時")
	}
	defer resp.Body.Close()
	progress.http = resp.StatusCode
	switch resp.StatusCode {
	case 200:
	case 401, 403:
		return page, "", "", false, errSilverExpired
	case 429:
		_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4<<10))
		return page, "", resp.Header.Get("Retry-After"), true, nil
	default:
		return page, "", "", false, fmt.Errorf("官方服務回應 HTTP %d，已停止", resp.StatusCode)
	}
	const limit = 2 << 20
	body, err := io.ReadAll(io.LimitReader(resp.Body, limit+1))
	defer clear(body)
	if err != nil || len(body) > limit {
		return page, "", "", false, errSilverPage
	}
	cleanBody := bytes.TrimSpace(bytes.TrimPrefix(body, []byte("\xEF\xBB\xBF")))
	// 僅解出紀錄所需資料，永遠不回傳原始本文或服務端錯誤訊息。
	var envelope struct {
		Code    flex            `json:"code"`
		RetCode flex            `json:"retcode"`
		Data    json.RawMessage `json:"data"`
	}
	if json.Unmarshal(cleanBody, &envelope) != nil {
		return page, "", "", false, fmt.Errorf("%w（非有效 JSON）", errSilverPage)
	}
	if envelope.Code == "" && envelope.RetCode != "" {
		envelope.Code = envelope.RetCode
	}
	if envelope.Code == "" {
		return page, "", "", false, fmt.Errorf("%w（缺少 code 欄位）", errSilverPage)
	}
	if envelope.Code != "0" {
		code := string(envelope.Code)
		switch code {
		case "401", "403", "-7399":
			return page, "", "", false, fmt.Errorf("%w（代碼 %s）", errSilverExpired, code)
		}
		if silverCodeNum.MatchString(code) {
			return page, "", "", false, fmt.Errorf("官方回傳非成功代碼（代碼 %s），請確認分池授權是否仍有效", code)
		}
		return page, "", "", false, errors.New("官方回傳非成功代碼，請確認分池授權是否仍有效")
	}
	rawData := bytes.TrimSpace(envelope.Data)
	// PHP 空陣列、空物件或 null 代表此卡池尚無紀錄。
	if len(rawData) == 0 || bytes.Equal(rawData, []byte("null")) || bytes.Equal(rawData, []byte("[]")) || bytes.Equal(rawData, []byte("{}")) {
		page.Number = n
		page.Code = new(int)
		page.Data.Total = "0"
		page.Data.Rows = []silverLog{}
		return page, "", "", false, nil
	}
	var pageStr, totalStr, nextStr string
	var rawRows []json.RawMessage
	if rawData[0] == '[' {
		if json.Unmarshal(rawData, &rawRows) != nil {
			return page, "", "", false, fmt.Errorf("%w（data 陣列結構不符）", errSilverPage)
		}
		totalStr = "1"
	} else {
		var dataObj map[string]json.RawMessage
		if json.Unmarshal(rawData, &dataObj) != nil {
			return page, "", "", false, fmt.Errorf("%w（data 結構不符）", errSilverPage)
		}
		lowerData := buildLowerRawMap(dataObj)
		pageStr = pickScalarField(dataObj, lowerData, true, "page", "current_page", "cur_page", "page_num", "pageNum")
		totalStr = pickScalarField(dataObj, lowerData, true, "total_page", "totalPage", "total_pages", "totalPages", "page_total", "pages", "page_count")
		nextStr = pickScalarField(dataObj, lowerData, false, "next_cursor", "nextCursor", "cursor", "next")
		var ok bool
		rawRows, ok = extractSilverRawRows(dataObj, lowerData)
		if !ok {
			if totalStr == "" || totalStr == "0" {
				rawRows = []json.RawMessage{}
			} else {
				return page, "", "", false, fmt.Errorf("%w（缺少 log_data 或 list，data 欄位：%s）", errSilverPage, safeJSONKeys(dataObj, access.value))
			}
		}
	}
	if len(nextStr) > 4096 {
		return page, "", "", false, errSilverPage
	}
	rows := make([]silverLog, 0, len(rawRows))
	for _, rawRow := range rawRows {
		row, err := decodeSilverRawRow(rawRow, access.value)
		if err != nil {
			return page, "", "", false, err
		}
		rows = append(rows, row)
	}
	page.Number = n
	page.Code = new(int)
	page.Data.Page = flex(pageStr)
	page.Data.Total = flex(totalStr)
	page.Data.Rows = rows
	return page, nextStr, "", false, nil
}

// 診斷只使用本機固定名稱、計數、HTTP 狀態、安全的欄位鍵名和經過篩選的錯誤。
type silverProgress struct {
	http, pages, total, received, parsed, added, duplicates, retries int
	note                                                             string
}

func (p silverProgress) summary(pool, reason string) string {
	status := "未取得 HTTP 回應"
	if p.http > 0 {
		status = fmt.Sprintf("HTTP %d", p.http)
	}
	pages := strconv.Itoa(p.pages)
	if p.total > 0 {
		pages += "/" + strconv.Itoa(p.total)
	}
	return fmt.Sprintf("%s（%s）讀取 %s 頁，收到 %d 筆，解析 %d 筆，新增 %d 筆，重複 %d 筆。%s", pool, status, pages, p.received, p.parsed, p.added, p.duplicates, reason)
}

func readSilverPool(ctx context.Context, client *http.Client, region string, access silverPoolAccess, progress *silverProgress) ([]importRow, error) {
	var pages []silverPage
	total, count := 1, 0
	seen := map[string]bool{}
	cursor := ""
	for n := 1; n <= total; n++ {
		if n > 1 && silverRateLimit.PageDelay > 0 {
			if err := silverSleep(ctx, silverRateLimit.PageDelay); err != nil {
				return nil, errors.New("查詢中止")
			}
		}
		progress.http = 0
		p, next, err := fetchSilverPage(ctx, client, region, access, n, cursor, progress)
		if err != nil {
			return nil, fmt.Errorf("第 %d 頁：%w", n, err)
		}
		progress.pages++
		progress.received += len(p.Data.Rows)
		if n == 1 {
			if len(p.Data.Rows) == 0 {
				if p.Data.Total == "1" {
					progress.total = 1
				}
				return nil, nil
			}
			if p.Data.Total == "" || p.Data.Total == "0" {
				if next != "" {
					total = 20000
				} else {
					total = 1
					progress.total = 1
				}
			} else {
				total, err = strconv.Atoi(string(p.Data.Total))
				if err != nil || total < 1 || total > 20000 {
					return nil, fmt.Errorf("%w（total_page 無效）", errSilverPage)
				}
				progress.total = total
			}
		} else {
			// 官方前端只在第 1 頁讀取 total_page，後續頁省略、回傳 0 或數字浮動皆以第 1 頁為準，不丟棄已讀紀錄。
			p.Data.Total = flex(strconv.Itoa(total))
			if len(p.Data.Rows) == 0 {
				progress.note = fmt.Sprintf("第 %d 頁無更多資料，已保留先前紀錄。", n)
				break
			}
			if len(pages) > 0 && slices.Equal(p.Data.Rows, pages[len(pages)-1].Data.Rows) {
				progress.received -= len(p.Data.Rows)
				progress.note = fmt.Sprintf("第 %d 頁與前頁相同，已停止翻頁並保留先前紀錄。", n)
				break
			}
		}
		count += len(p.Data.Rows)
		if count > 100000 {
			return nil, errors.New("單池資料量超出上限")
		}
		for _, row := range p.Data.Rows {
			if len(row.Name) > 240 || len(row.Pool) > 240 || len(row.Date) > 64 || len(row.Level) > 32 || len(row.Rarity) > 32 || len(row.SeqID) > 64 {
				return nil, fmt.Errorf("%w（欄位長度異常，欄位：%s）", errSilverPage, row.RawKeys)
			}
		}
		pages = append(pages, p)
		if n < total {
			if next == "" {
				// 若第 1 頁沒有提供 total_page（純游標模式），無下一頁游標即結束。
				// 若第 1 頁明確給了 total_page > 1，比照官方前端仍以空游標嘗試下一頁，遇空頁或重複頁再停。
				if progress.total == 0 {
					break
				}
				cursor = ""
				continue
			}
			if seen[next] {
				if progress.total > 0 && n < progress.total {
					progress.note = fmt.Sprintf("第 %d 頁游標重複，已停止翻頁並保留已讀紀錄。", n)
				}
				break
			}
			seen[next] = true
			cursor = next
		}
	}
	return silverPagesDirect(access.pool, pages)
}

func (s *server) silverDirect(r *http.Request) (any, error) {
	return s.readSilver(r, silverHTTPClient(nil))
}

func (s *server) readSilver(r *http.Request, client *http.Client) (any, error) {
	const max = 64 << 10
	input, err := io.ReadAll(io.LimitReader(r.Body, max+1))
	if err != nil || len(input) > max {
		clear(input)
		client.CloseIdleConnections()
		log.Print("白銀直讀 輸入無效，未連線，新增 0 筆")
		return nil, errSilverFormat
	}
	return s.readSilverInput(r.Context(), client, input, r.URL.Query().Get("pool"))
}

// readSilverInput 以記憶體中的完整字串執行直讀。字串可能來自使用者貼上，
// 或由本機「一鍵取得」模組（silver-oneclick）產生後交回，兩條路共用同一條讀取邏輯。
// 本函式負責清零 input 與關閉閒置連線。
func (s *server) readSilverInput(parent context.Context, client *http.Client, input []byte, pool string) (any, error) {
	defer client.CloseIdleConnections()
	defer clear(input)
	a, err := parseSilverAccess(input, pool)
	if err != nil {
		log.Print("白銀直讀 輸入無效，未連線，新增 0 筆")
		return nil, fmt.Errorf("%w。未連線，新增 0 筆", err)
	}
	ctx, cancel := context.WithTimeout(parent, 10*time.Minute)
	defer cancel()
	defer func() {
		for i := range a.pools {
			clear(a.pools[i].value)
		}
	}()
	res := newImportResult()
	counts := map[string]int{}
	var details []string
	var succeededPools, failedPools []string
	failures := 0
	for idx, access := range a.pools {
		name := poolTypeName(gameSilver, access.pool)
		if idx > 0 && silverRateLimit.PoolDelay > 0 {
			if err := silverSleep(ctx, silverRateLimit.PoolDelay); err != nil {
				clear(access.value)
				var progress silverProgress
				failures++
				failedPools = append(failedPools, name)
				detail := progress.summary(name, "查詢已取消或逾時，此池未寫入。")
				log.Print("白銀直讀 ", detail)
				details = append(details, detail)
				break
			}
		}
		var progress silverProgress
		part, err := readSilverPool(ctx, client, a.region, access, &progress)
		clear(access.value)
		reason := ""
		if err == nil && ctx.Err() != nil {
			err = errors.New("查詢已取消或逾時")
		}
		if err == nil && len(part) > 0 {
			progress.parsed = len(part)
			for i := range part {
				part[i].Game = gameSilver
				part[i].UID = a.uid
				part[i].Count = 1
			}
			// 同一池的序號須由完整快照產生，其他池失敗不影響此池。
			single := newImportResult()
			if impErr := s.store.importRows(part, "silver-direct", single); impErr != nil {
				if strings.Contains(impErr.Error(), "與已有紀錄衝突") {
					err = impErr
				} else {
					err = errors.New("資料庫寫入失敗，請核對本機資料庫權限或既有紀錄")
				}
			} else {
				progress.added = single.Added[gameSilver]
				progress.duplicates = len(part) - progress.added
				res.Added[gameSilver] += progress.added
				res.Skipped[gameSilver] += progress.duplicates
			}
		}
		if err != nil {
			failures++
			failedPools = append(failedPools, name)
			reason = err.Error() + "，此池未寫入。"
		} else {
			succeededPools = append(succeededPools, name)
			counts[name] = len(part)
			if len(part) == 0 {
				reason = "官方回傳空清單，請確認卡池。"
			} else if progress.added == 0 {
				reason = "全部已匯入。"
			}
			if progress.note != "" {
				reason = progress.note + reason
			}
			if progress.retries > 0 {
				reason = fmt.Sprintf("（遇限流已自動重試 %d 次）%s", progress.retries, reason)
			}
		}
		detail := progress.summary(name, reason)
		log.Print("白銀直讀 ", detail)
		details = append(details, detail)
		if ctx.Err() != nil {
			break
		}
	}
	if len(a.pools) > 1 {
		var parts []string
		if len(succeededPools) > 0 {
			parts = append(parts, "成功："+strings.Join(succeededPools, "、"))
		} else {
			parts = append(parts, "成功：無")
		}
		if len(failedPools) > 0 {
			parts = append(parts, "仍需重試："+strings.Join(failedPools, "、"))
		}
		summaryLine := "卡池結果彙整｜" + strings.Join(parts, "；")
		log.Print("白銀直讀 ", summaryLine)
		details = append(details, summaryLine)
	}
	if failures > 0 && len(counts) == 0 {
		return nil, errors.New(strings.Join(details, "\n"))
	}
	return struct {
		*ImportResult
		UID            string         `json:"uid"`
		Counts         map[string]int `json:"counts"`
		Details        []string       `json:"details"`
		Failures       int            `json:"failures"`
		SucceededPools []string       `json:"succeededPools,omitempty"`
		FailedPools    []string       `json:"failedPools,omitempty"`
	}{res, a.uid, counts, details, failures, succeededPools, failedPools}, nil
}
