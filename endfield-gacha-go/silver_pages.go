package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"regexp"
	"slices"
	"sort"
	"strconv"
	"strings"
	"time"
)

// 官方頁面未必回傳頁碼。Number 由玩家對照畫面填寫，Page 用於交叉檢查。
// 僅保留顯示及驗證所需欄位，不保存原始 JSON、游標或網路請求。
type silverPage struct {
	Number int  `json:"number"`
	Code   *int `json:"code"`
	Data   struct {
		Page  flex        `json:"page"`
		Total flex        `json:"total_page"`
		Rows  []silverLog `json:"log_data"`
	} `json:"data"`
}

type silverLog struct {
	Name      string `json:"item_name"`
	Pool      string `json:"pool_type_name"`
	Level     flex   `json:"level"`
	Date      flex   `json:"date"`
	Rarity    flex   `json:"-"` // level 缺省時容許改由 rarity/star/rank 映射
	IsUp      string `json:"-"` // 選填：is_up / featured 等標記
	SeqID     string `json:"-"` // 選填：單抽原生序號（僅在嚴格遞增正整數時採用）
	RawKeys   string `json:"-"` // 安全診斷用：僅記錄排序後的 JSON 欄位名稱，絕不含值
	NonObject bool   `json:"-"` // 單筆不是 JSON 物件時標記
}

var safeDiagKeyRe = regexp.MustCompile(`^[A-Za-z0-9_.-]{1,48}$`)
var safeDiagDigitsOnlyRe = regexp.MustCompile(`^[0-9]{9,}$`)

// safeJSONKeys 僅回傳 JSON 物件的欄位名稱清單（值一律遮蔽）；若鍵名異常或含機敏字串則以 <redacted> 取代。
func safeJSONKeys(obj map[string]json.RawMessage, secret []byte) string {
	if len(obj) == 0 {
		return "keys=[]"
	}
	keys := make([]string, 0, len(obj))
	for k := range obj {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	const maxKeys = 24
	truncated := false
	if len(keys) > maxKeys {
		keys = keys[:maxKeys]
		truncated = true
	}
	out := make([]string, 0, len(keys))
	for _, k := range keys {
		clean := k
		lower := strings.ToLower(clean)
		if !safeDiagKeyRe.MatchString(clean) ||
			safeDiagDigitsOnlyRe.MatchString(clean) ||
			strings.Contains(lower, "bearer") ||
			strings.Contains(lower, "http") ||
			(len(secret) > 0 && strings.Contains(clean, string(secret))) {
			clean = "<redacted>"
		}
		out = append(out, clean)
	}
	sort.Strings(out)
	if truncated {
		out = append(out, "...")
	}
	return "keys=[" + strings.Join(out, ", ") + "]"
}

func formatSilverDiagErr(loc, msg, rawKeys string, includeKeys bool) error {
	if !includeKeys || rawKeys == "" {
		return fmt.Errorf("%s%s", loc, msg)
	}
	return fmt.Errorf("%s%s（欄位：%s）", loc, msg, rawKeys)
}

var normalizeSilverPool = strings.NewReplacer(
	"时", "時", "剧", "劇", "独", "獨", "驻", "駐", "启", "啟",
	"常駐", "固定",
)

// silverPoolOfLabel 把已知的中英文破幕類型名稱或官方卡池 ID 對應到內部卡池鍵；不認得回傳空字串。
func silverPoolOfLabel(label string) string {
	norm := normalizeSilverPool.Replace(strings.TrimSpace(strings.TrimPrefix(label, "\uFEFF")))
	if norm == "" {
		return ""
	}
	if idPool, ok := silverPoolIDs[norm]; ok {
		return idPool
	}
	switch norm {
	case "限時劇目", "限定劇目", "限時角色", "限定角色":
		return "limited"
	case "固定劇目", "標準劇目", "常駐角色", "固定角色":
		return "standard"
	case "限時獨白", "限定獨白", "限時武器", "限定武器":
		return "motive"
	case "固定獨白", "標準獨白", "常駐武器", "固定武器":
		return "smotive"
	case "首演", "首演劇目", "首演破幕", "破幕首演", "新手劇目", "新手破幕", "初演", "新手池":
		return "debut"
	}
	clean := strings.ToLower(strings.Join(strings.Fields(strings.NewReplacer("-", " ", "_", " ").Replace(norm)), " "))
	switch clean {
	case "limited repertoire", "limited time repertoire", "limited character", "character event", "limited":
		return "limited"
	case "standard repertoire", "standard character", "permanent repertoire", "standard":
		return "standard"
	case "limited monologue", "limited time monologue", "limited motive", "limited time motive", "limited weapon", "motive":
		return "motive"
	case "standard monologue", "standard motive", "permanent monologue", "standard weapon", "smotive":
		return "smotive"
	case "debut", "debut performance", "debut repertoire", "debut curtain", "beginner repertoire", "novice repertoire", "a new curtain rises":
		return "debut"
	}
	return ""
}

func silverPoolMatches(pool, label string) bool {
	_, ok := gameOf(gameSilver).category(pool)
	return ok && silverPoolOfLabel(label) == pool
}

// 直讀模式的分池授權已由官方伺服器綁定卡池 ID；空標籤直接採用授權綁定的卡池，僅擋下非法字元或明確屬於其他卡池的標籤。
func silverPoolAllowedDirect(pool, label string) bool {
	if _, ok := gameOf(gameSilver).category(pool); !ok {
		return false
	}
	label = strings.TrimSpace(strings.TrimPrefix(label, "\uFEFF"))
	if label == "" {
		return true
	}
	if !validSilverName(label) {
		return false
	}
	matched := silverPoolOfLabel(label)
	return matched == "" || matched == pool
}

var silverTZTailRe = regexp.MustCompile(`(?i)\s*(?:\((?:utc|gmt)?\s*[+-]?\d{1,2}(?::?\d{2})?\)|(?:utc|gmt)\s*[+-]?\d{1,2}(?::?\d{2})?|(?:utc|gmt)|[+-]\d{2}:?\d{2}|z)$`)

func padSilverTimePart(timePart string) string {
	timePart = strings.TrimSpace(timePart)
	ampm := ""
	upper := strings.ToUpper(timePart)
	if strings.HasSuffix(upper, " AM") || strings.HasSuffix(upper, " PM") {
		ampm = upper[len(upper)-3:]
		timePart = strings.TrimSpace(timePart[:len(timePart)-3])
	}
	frac := ""
	if dot := strings.IndexByte(timePart, '.'); dot >= 0 {
		frac = timePart[dot:]
		timePart = timePart[:dot]
	}
	parts := strings.Split(timePart, ":")
	if len(parts) >= 2 && len(parts) <= 3 {
		for i := range parts {
			if len(parts[i]) == 1 && parts[i][0] >= '0' && parts[i][0] <= '9' {
				parts[i] = "0" + parts[i]
			}
		}
		timePart = strings.Join(parts, ":")
	}
	return timePart + frac + ampm
}

func parseSilverUnix(s string) (time.Time, string, bool) {
	// 支援 10 位秒、13 位毫秒、16 位微秒、19 位奈秒，或含小數點的秒數時間戳。
	if strings.Contains(s, ".") {
		f, err := strconv.ParseFloat(s, 64)
		if err != nil {
			return time.Time{}, "", false
		}
		sec := int64(f)
		nsec := int64((f - float64(sec)) * 1e9)
		t := time.Unix(sec, nsec).UTC()
		if t.Year() >= 2020 && t.Year() <= 2100 {
			return t, t.Format(time.DateTime), true
		}
		return time.Time{}, "", false
	}
	n, err := strconv.ParseInt(s, 10, 64)
	if err != nil {
		return time.Time{}, "", false
	}
	var t time.Time
	switch len(s) {
	case 10:
		t = time.Unix(n, 0).UTC()
	case 13:
		t = time.UnixMilli(n).UTC()
	case 16:
		t = time.UnixMicro(n).UTC()
	case 19:
		t = time.Unix(0, n).UTC()
	default:
		return time.Time{}, "", false
	}
	if t.Year() >= 2020 && t.Year() <= 2100 {
		if len(s) == 10 || len(s) == 13 {
			return t, s, true
		}
		return t, t.Format(time.DateTime), true
	}
	return time.Time{}, "", false
}

// 伺服器時間沒有時區，優先保留原始日期與時間順序，並相容斜線、句點、美歐月日年、中文字隔、ISO-8601 與 Unix 時間戳。
func parseSilverDate(raw string) (time.Time, string, bool) {
	s := strings.TrimSpace(strings.TrimPrefix(raw, "\uFEFF"))
	if s == "" {
		return time.Time{}, "", false
	}
	if len(s) == 14 {
		if t, err := time.Parse("20060102150405", s); err == nil && t.Year() >= 2020 && t.Year() <= 2100 {
			return t, t.Format(time.DateTime), true
		}
	}
	if len(s) >= 10 && len(s) <= 22 && s[0] >= '0' && s[0] <= '9' && !strings.ContainsAny(s, "-/: T年月日") {
		if t, stamp, ok := parseSilverUnix(s); ok {
			return t, stamp, true
		}
	}
	for _, layout := range []string{
		time.RFC3339Nano,
		time.RFC3339,
		"2006-01-02 15:04:05 -0700",
		"2006-01-02 15:04:05 -07:00",
		"2006-01-02 15:04:05Z07:00",
		"2006-01-02 15:04:05.999999999 -0700",
		"2006-01-02 15:04:05.999999999 -07:00",
		"2006-01-02T15:04:05",
		"2006-01-02T15:04:05.999999999",
		"2006-01-02T15:04",
	} {
		if t, err := time.Parse(layout, s); err == nil {
			return t, t.Format(time.DateTime), true
		}
	}
	clean := silverTZTailRe.ReplaceAllString(s, "")
	clean = strings.NewReplacer("年", "-", "月", "-", "日", " ", "時", ":", "时", ":", "分", ":", "秒", "").Replace(clean)
	clean = strings.TrimSpace(strings.TrimSuffix(clean, ":"))
	clean = strings.Join(strings.Fields(clean), " ")

	candidates := []string{clean}
	if idx := strings.IndexAny(clean, " T"); idx > 0 {
		datePart := strings.NewReplacer("/", "-", ".", "-").Replace(clean[:idx])
		timePart := padSilverTimePart(clean[idx+1:])
		candidates = append(candidates, datePart+" "+timePart)
	} else {
		candidates = append(candidates, strings.NewReplacer("/", "-", ".", "-").Replace(clean))
	}
	layouts := []string{
		"2006-01-02 15:04:05",
		"2006-01-02 15:04:05.999999999",
		"2006-01-02 15:04",
		"2006-1-2 15:04:05",
		"2006-1-2 15:04:05.999999999",
		"2006-1-2 15:04",
		"2006-01-02 03:04:05 PM",
		"2006-01-02 3:04:05 PM",
		"2006-01-02 03:04 PM",
		"2006-01-02 3:04 PM",
		"2006-1-2 03:04:05 PM",
		"2006-1-2 3:04:05 PM",
		"2006-1-2 03:04 PM",
		"2006-1-2 3:04 PM",
		"01-02-2006 15:04:05",
		"1-2-2006 15:04:05",
		"01-02-2006 15:04",
		"1-2-2006 15:04",
		"01-02-2006 03:04:05 PM",
		"1-2-2006 3:04:05 PM",
		"01-02-2006 03:04 PM",
		"1-2-2006 3:04 PM",
		"02-01-2006 15:04:05",
		"2-1-2006 15:04:05",
		"02-01-2006 15:04",
		"2-1-2006 15:04",
		"Jan 2, 2006 15:04:05",
		"Jan 02, 2006 15:04:05",
		"Jan 2, 2006 15:04",
		"Jan 2, 2006 03:04:05 PM",
		"Jan 2, 2006 3:04:05 PM",
		"Jan 2, 2006 03:04 PM",
		"Jan 2, 2006 3:04 PM",
		"January 2, 2006 15:04:05",
		"January 2, 2006 15:04",
		"2 Jan 2006 15:04:05",
		"02 Jan 2006 15:04:05",
		"2006-Jan-02 15:04:05",
		"2006-01-02",
		"2006-1-2",
		"01-02-2006",
		"02-01-2006",
	}
	for _, cand := range candidates {
		for _, layout := range layouts {
			if t, err := time.Parse(layout, cand); err == nil && t.Year() >= 2020 && t.Year() <= 2100 {
				return t, t.Format(time.DateTime), true
			}
		}
	}
	return time.Time{}, "", false
}

// parseSilverLevel 把官方 level（0..4 或樣式名稱）或星級（rarity/star 3..5）映射成星級與限定標記。
func parseSilverLevel(pool string, entry silverLog) (rank int, kind string, ok bool) {
	norm := func(raw string) string {
		s := strings.ToLower(strings.TrimSpace(strings.TrimPrefix(raw, "\uFEFF")))
		if strings.HasSuffix(s, ".0") {
			if _, err := strconv.Atoi(s[:len(s)-2]); err == nil {
				s = s[:len(s)-2]
			}
		}
		return s
	}
	isUpFlag := func(raw string) bool {
		switch strings.ToLower(strings.TrimSpace(raw)) {
		case "1", "true", "yes", "up":
			return true
		}
		return false
	}
	lv := norm(string(entry.Level))
	if lv != "" {
		switch lv {
		case "0", "normal", "blue", "common", "r":
			return 3, "", true
		case "1", "purple", "sr", "epic":
			return 4, "", true
		case "2", "purple_up", "purple-up", "purpleup":
			return 4, "", true
		case "3", "yellow", "gold", "orange", "ssr", "legendary":
			if gameOf(gameSilver).FeaturedLimits[pool] > 0 && isUpFlag(entry.IsUp) {
				return 5, "f", true
			}
			return 5, "", true
		case "4", "yellow_up", "yellow-up", "yellowup", "gold_up", "gold-up", "ssr_up":
			if gameOf(gameSilver).FeaturedLimits[pool] > 0 {
				return 5, "f", true
			}
			return 5, "", true
		default:
			return 0, "", false
		}
	}
	rar := norm(string(entry.Rarity))
	if rar != "" {
		rar = strings.TrimSpace(strings.NewReplacer("★", "", "*", "", "星", "", "-star", "", "_star", "", "stars", "", "star", "").Replace(rar))
		switch rar {
		case "3":
			return 3, "", true
		case "4":
			return 4, "", true
		case "5":
			if gameOf(gameSilver).FeaturedLimits[pool] > 0 && isUpFlag(entry.IsUp) {
				return 5, "f", true
			}
			return 5, "", true
		}
	}
	return 0, "", false
}

// 第 1 頁最新。先驗證同一次完整快照，再反轉成共用統計所需的舊至新順序。
func silverPages(pool string, pages []silverPage) ([]importRow, error) {
	return parseSilverPages(pool, pages, true)
}

func silverPagesDirect(pool string, pages []silverPage) ([]importRow, error) {
	return parseSilverPages(pool, pages, false)
}

func parseSilverPages(pool string, pages []silverPage, strictPool bool) ([]importRow, error) {
	if len(pages) == 0 {
		return nil, errors.New("請加入官方紀錄頁")
	}
	var ordered [][]silverLog
	if strictPool {
		total, err := strconv.Atoi(string(pages[0].Data.Total))
		if err != nil || total < 1 || total > 20000 {
			return nil, errors.New("官方總頁數無效或沒有紀錄")
		}
		ordered = make([][]silverLog, total)
		for _, p := range pages {
			n := p.Number
			if p.Code == nil || *p.Code != 0 {
				return nil, fmt.Errorf("第 %d 頁不是成功的官方回應", n)
			}
			if n < 1 || n > total || (p.Data.Page != "" && string(p.Data.Page) != strconv.Itoa(n)) {
				return nil, fmt.Errorf("第 %d 頁頁碼不符，請核對畫面", n)
			}
			if ordered[n-1] != nil {
				return nil, fmt.Errorf("第 %d 頁重複", n)
			}
			if string(p.Data.Total) != strconv.Itoa(total) {
				return nil, fmt.Errorf("第 %d 頁總頁數不一致，請重新取得同一批紀錄", n)
			}
			if len(p.Data.Rows) == 0 {
				return nil, fmt.Errorf("第 %d 頁沒有 log_data 紀錄", n)
			}
			ordered[n-1] = p.Data.Rows
		}
	} else {
		// 直讀模式已依序向官方取頁；保留已讀到的每一頁，不因總頁數浮動或提前結束而丟棄整池。
		ordered = make([][]silverLog, 0, len(pages))
		for _, p := range pages {
			if p.Code == nil || *p.Code != 0 {
				return nil, fmt.Errorf("第 %d 頁不是成功的官方回應", p.Number)
			}
			if len(p.Data.Rows) == 0 {
				continue
			}
			ordered = append(ordered, p.Data.Rows)
		}
		if len(ordered) == 0 {
			return nil, nil
		}
	}

	var rows []importRow
	var nativeSeqs []string
	var previous time.Time
	total := len(ordered)
	for i, page := range ordered {
		if page == nil {
			return nil, fmt.Errorf("缺少第 %d 頁（共 %d 頁）", i+1, total)
		}
		if strictPool && i > 0 && slices.Equal(page, ordered[i-1]) {
			return nil, fmt.Errorf("第 %d 與 %d 頁內容完全相同，請核對是否重複貼上", i, i+1)
		}
		for j, entry := range page {
			loc := fmt.Sprintf("第 %d 頁第 %d 筆", i+1, j+1)
			if entry.NonObject {
				return nil, formatSilverDiagErr(loc, "格式不是 JSON 物件", entry.RawKeys, !strictPool)
			}
			poolOK := silverPoolMatches(pool, entry.Pool)
			if !strictPool {
				poolOK = silverPoolAllowedDirect(pool, entry.Pool)
			}
			if !poolOK {
				return nil, formatSilverDiagErr(loc, "的破幕類型不明或與所選卡池不符", entry.RawKeys, !strictPool)
			}
			name := strings.TrimSpace(strings.TrimPrefix(entry.Name, "\uFEFF"))
			if name == "" || !validSilverName(name) {
				return nil, formatSilverDiagErr(loc, "名稱無效", entry.RawKeys, !strictPool)
			}
			rank, kind, ok := parseSilverLevel(pool, entry)
			if !ok {
				return nil, formatSilverDiagErr(loc, "的 level 不明", entry.RawKeys, !strictPool)
			}
			t, stamp, ok := parseSilverDate(string(entry.Date))
			if !ok {
				return nil, formatSilverDiagErr(loc, "日期須為 YYYY-MM-DD HH:MM:SS", entry.RawKeys, !strictPool)
			}
			if strictPool && !previous.IsZero() && t.After(previous) {
				return nil, fmt.Errorf("%s時間順序不符，請由最新頁開始編號", loc)
			}
			previous = t
			rows = append(rows, importRow{NativeType: pool, Rank: rank, Name: name, TimeRaw: stamp, TimeMs: t.UnixMilli(), ItemType: kind})
			nativeSeqs = append(nativeSeqs, strings.TrimSpace(entry.SeqID))
		}
	}
	slices.Reverse(rows)
	slices.Reverse(nativeSeqs)
	useNative := !strictPool && silverUseNativeSeqs(nativeSeqs)
	for i := range rows {
		if useNative {
			rows[i].RecordID = nativeSeqs[i]
		} else {
			rows[i].RecordID = strconv.Itoa(i + 1)
		}
	}
	return rows, nil
}

// silverUseNativeSeqs 僅在全部紀錄皆具備嚴格遞增的正整數序號時採用原生序號，確保 pulls 排序與保底順序一致。
func silverUseNativeSeqs(seqs []string) bool {
	if len(seqs) == 0 {
		return false
	}
	var prev uint64
	for i, s := range seqs {
		if s == "" || len(s) > 20 {
			return false
		}
		v, err := strconv.ParseUint(s, 10, 64)
		if err != nil || v == 0 {
			return false
		}
		if i > 0 && v <= prev {
			return false
		}
		prev = v
	}
	return true
}
