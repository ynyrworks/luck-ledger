package main

import (
	"bytes"
	"context"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log"
	"net/http"
	"net/http/httptest"
	"slices"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func stubSilverSleep(t *testing.T) *[]time.Duration {
	t.Helper()
	var slept []time.Duration
	old := silverSleep
	silverSleep = func(ctx context.Context, d time.Duration) error {
		if err := ctx.Err(); err != nil {
			return err
		}
		slept = append(slept, d)
		return nil
	}
	t.Cleanup(func() { silverSleep = old })
	return &slept
}

type silverFixture func(*http.Request) (*http.Response, error)

func (fn silverFixture) RoundTrip(r *http.Request) (*http.Response, error) { return fn(r) }

func silverFakeValue() string {
	b := make([]byte, 20)
	rand.Read(b)
	return hex.EncodeToString(b)
}

func silverReply(code int, s string) *http.Response {
	return &http.Response{StatusCode: code, Header: make(http.Header), Body: io.NopCloser(strings.NewReader(s))}
}

const silverDirectPath = "/api/silverpalace/direct"

func TestSilverDirect(t *testing.T) {
	stubSilverSleep(t)
	s, h := testServer(t)
	x, y := silverFakeValue(), silverFakeValue()
	input := "123|976|2001:" + x + "|3001:" + y
	const first = `{"code":0,"data":{"total_page":2,"next_cursor":"t+/=","log_data":[{"item_name":"B","level":4,"date":"2026-12-18 10:00:00","pool_type_name":"Limited-Time Repertoire"}]}}`
	const second = `{"code":0,"data":{"page":"2","log_data":[{"item_name":"A","level":"0","date":"2026-12-17 10:00:00","pool_type_name":"Limited Repertoire"}]}}`
	const other = `{"code":0,"data":{"total_page":"1","list":[{"item_name":"C","level":1,"date":"2026-12-18 10:00:00","pool_type_name":"Limited-Time Monologue"}]}}`
	w := httptest.NewRecorder()
	h.ServeHTTP(w, httptest.NewRequest("POST", silverDirectPath, nil))
	if w.Code != 403 {
		t.Fatal("應拒絕未授權的本機請求")
	}
	if w := post(h, silverDirectPath, "https://invalid.example"); w.Code != 400 {
		t.Fatal("不應接受網址")
	}
	for _, pool := range []string{"", "limited"} {
		calls := 0
		client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
			calls++
			if r.URL.Host != "pd-release-asia-gacha.silverpalacegame.com" || r.URL.Scheme != "https" || r.URL.Path != "/server/index.php/gacha/get_list" || r.Method != "GET" || r.Header.Get("Cookie") != "" || strings.Contains(r.URL.RawQuery, x) || strings.Contains(r.URL.RawQuery, y) {
				t.Fatal("查詢邊界不符")
			}
			q := r.URL.Query()
			auth := r.Header.Get("Authorization")
			if q.Get("t") == "" {
				t.Fatal("缺少時間")
			}
			switch {
			case auth == "Bearer "+x && q.Get("page") == "1" && q.Get("cursor") == "":
				return silverReply(200, first), nil
			case auth == "Bearer "+x && q.Get("page") == "2" && q.Get("cursor") == "t+/=":
				return silverReply(200, second), nil
			case auth == "Bearer "+y && q.Get("page") == "1" && q.Get("cursor") == "":
				return silverReply(200, other), nil
			default:
				t.Fatal("授權或游標錯誤")
				return nil, nil
			}
		}))
		r := httptest.NewRequest("POST", silverDirectPath+"?pool="+pool, strings.NewReader(input))
		result, err := s.readSilver(r, client)
		if err != nil {
			t.Fatal(err)
		}
		data, _ := json.Marshal(result)
		if strings.Contains(string(data), x) || strings.Contains(string(data), y) {
			t.Fatal("不應回傳授權")
		}
		var res ImportResult
		if json.Unmarshal(data, &res) != nil {
			t.Fatal("無效匯入結果")
		}
		if pool == "" && (calls != 3 || res.Added[gameSilver] != 3) || pool != "" && (calls != 2 || res.Skipped[gameSilver] != 2) {
			t.Fatal("多池、重複或篩選不符")
		}
	}
	accounts, err := s.store.accounts()
	if err != nil || len(accounts) != 1 || accounts[0].HasToken || accounts[0].UID != "SP-976-123" {
		t.Fatal("帳號不符")
	}
	records, err := s.store.pulls(accounts[0].ID, "")
	if err != nil || len(records) != 3 || records[0].ItemName != "A" || records[1].ItemName != "B" {
		t.Fatal("紀錄順序不符")
	}
	stats := computeStats(records)
	if len(stats) != 2 || stats[0].Six != 1 || stats[0].SinceFeatured == nil || *stats[0].SinceFeatured != 0 || stats[1].Five != 1 {
		t.Fatal("統計不符")
	}
	var n int
	if err := s.store.db.QueryRow("SELECT count(*) FROM records WHERE raw_json<>'' OR source<>'silver-direct'").Scan(&n); err != nil || n != 0 {
		t.Fatal("來源或原始內容不符")
	}
}

func TestSilverDirectRejectsUnsafeAndIncomplete(t *testing.T) {
	stubSilverSleep(t)
	s, _ := testServer(t)
	x := silverFakeValue()
	for _, bad := range []string{"", "1|999|2001:" + x, "1|976|2001:" + x + "|2001:" + x, "1|976|9999:" + x, "1|976|2001:a\r\nb", "1|976|2001:" + strings.Repeat("z", 8193)} {
		if _, err := parseSilverAccess([]byte(bad), ""); err == nil {
			t.Fatal("應拒絕格式錯誤")
		}
	}
	if silverHTTPClient(nil).Transport.(*http.Transport).Proxy != nil {
		t.Fatal("不可使用環境代理")
	}
	for _, test := range []string{"redirect", "network", "expired", "busy", "missing", "echo", "repeat", "malformed"} {
		t.Run(test, func(t *testing.T) {
			called := 0
			client := silverHTTPClient(silverFixture(func(req *http.Request) (*http.Response, error) {
				called++
				if called == 1 {
					return silverReply(200, `{"code":0,"data":{"total_page":3,"next_cursor":77,"log_data":[{"item_name":"A","level":0,"pool_type_name":"限時劇目","date":"2026-12-17 10:00:00"}]}}`), nil
				}
				switch test {
				case "redirect":
					resp := silverReply(302, "")
					resp.Header.Set("Location", "https://invalid.example/"+x)
					return resp, nil
				case "network":
					return nil, errors.New(x)
				case "expired":
					return silverReply(200, `{"code":-1,"message":"`+x+`"}`), nil
				case "busy":
					return silverReply(429, x), nil
				case "missing":
					return silverReply(200, `{"code":0,"data":{"total_page":2,"log_data":[{}]}}`), nil
				case "echo":
					return silverReply(200, fmt.Sprintf(`{"code":0,"data":{"total_page":1,"log_data":[{"item_name":"%s","level":0,"pool_type_name":"限時劇目","date":"2026-12-17 10:00:00"}]}}`, x)), nil
				case "repeat":
					return silverReply(200, `{"code":0,"data":{"total_page":3,"next_cursor":77,"log_data":[{}]}}`), nil
				default:
					return silverReply(200, x), nil
				}
			}))
			_, err := s.readSilver(httptest.NewRequest("POST", silverDirectPath, strings.NewReader("12|977|2001:"+x)), client)
			wantCallsOK := called >= 2 && called <= 3
			if test == "busy" {
				wantCallsOK = called == 1+1+silverRateLimit.MaxRetries429
			} else if test == "redirect" {
				wantCallsOK = called == 2
			}
			if err == nil || strings.Contains(err.Error(), x) || strings.Contains(err.Error(), "https://") || !wantCallsOK {
				t.Fatalf("%s 應安全停止，不含授權或網址（called=%d err=%v）", test, called, err)
			}
			if accounts, err := s.store.accounts(); err != nil || len(accounts) > 0 {
				t.Fatal("不得寫入不完整的單池")
			}
		})
	}
}

func TestSilverDirectDiagnostics(t *testing.T) {
	stubSilverSleep(t)
	var buffer bytes.Buffer
	old := log.Writer()
	log.SetOutput(&buffer)
	defer log.SetOutput(old)
	for _, tc := range []struct {
		name       string
		status     int
		body, want string
		failed     bool
	}{
		{"empty", 200, `{"code":0,"data":{"total_page":0,"list":[]}}`, "官方回傳空清單", false},
		{"empty-php-array", 200, `{"code":0,"data":[]}`, "官方回傳空清單", false},
		{"empty-null", 200, `{"code":0,"data":null}`, "官方回傳空清單", false},
		{"empty-no-list", 200, `{"code":0,"data":{"total_page":0}}`, "官方回傳空清單", false},
		{"empty-page-zero", 200, `{"code":0,"data":{"page":0,"total_page":0,"log_data":[]}}`, "官方回傳空清單", false},
		{"empty-no-total", 200, `{"code":0,"data":{"log_data":[]}}`, "官方回傳空清單", false},
		{"unauthorized", 401, "", "官方未接受紀錄授權", true},
		{"expired-7399", 200, `{"code":-7399,"desc":"gacha_login_expired"}`, "代碼 -7399", true},
		{"nonzero-code", 200, `{"code":-1002,"desc":"raw_secret_desc"}`, "代碼 -1002", true},
		{"limited", 429, "", "限制查詢頻率", true},
		{"invalid", 200, `{"code":0,"data":{"total_page":1,"list":[{"pool_type_name":"Debut Performance","item_name":"A","level":1,"date":"?"}]}}`, "第 1 頁第 1 筆日期", true},
		{"wrongpool", 200, `{"code":0,"data":{"total_page":1,"list":[{"pool_type_name":"Limited Repertoire"}]}}`, "破幕類型", true},
		{"missing", 200, `{"code":0,"data":{"total_page":2,"list":[{}]}}`, "keys=[]", true},
		{"broken", 200, `{}`, "格式不符", true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			s, _ := testServer(t)
			buffer.Reset()
			x := silverFakeValue()
			client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
				body := tc.body
				if body == "" {
					body = x
				}
				return silverReply(tc.status, body), nil
			}))
			result, err := s.readSilver(httptest.NewRequest("POST", silverDirectPath, strings.NewReader("123|976|4001:"+x)), client)
			data, _ := json.Marshal(result)
			msg := string(data)
			if err != nil {
				msg = err.Error()
			}
			for _, v := range []string{msg, buffer.String()} {
				if (err != nil) != tc.failed || !strings.Contains(v, tc.want) || !strings.Contains(v, "新增 0 筆") || strings.Contains(v, x) || strings.Contains(v, "https://") || strings.Contains(v, "raw_secret_desc") || strings.Contains(v, "gacha_login_expired") || strings.Contains(buffer.String(), "SP-976-123") {
					t.Fatalf("%s 錯誤、空池或遮蔽診斷不符: %s", tc.name, v)
				}
			}
		})
	}
}

func TestSilverDirectIndependentPools(t *testing.T) {
	stubSilverSleep(t)
	s, _ := testServer(t)
	x, y := silverFakeValue(), silverFakeValue()
	client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
		if r.Header.Get("Authorization") == "Bearer "+x {
			return silverReply(403, x), nil
		}
		return silverReply(200, `{"code":"0","data":{"total_page":"1","log_data":[],"list":[{"item_name":"A","level":0,"pool_type_name":"Debut Performance","date":"2026-12-17 10:00:00"}]}}`), nil
	}))
	result, err := s.readSilver(httptest.NewRequest("POST", silverDirectPath, strings.NewReader("123|976|2001:"+x+"|4001:"+y)), client)
	data, _ := json.Marshal(result)
	if err != nil || !bytes.Contains(data, []byte(`"failures":1`)) || !bytes.Contains(data, []byte("HTTP 403")) || !bytes.Contains(data, []byte("讀取 1/1 頁，收到 1 筆，解析 1 筆，新增 1 筆")) {
		t.Fatal("部分成功診斷不符")
	}
	var count int
	if err := s.store.db.QueryRow("SELECT count(*) FROM records WHERE native_type='debut' AND source='silver-direct'").Scan(&count); err != nil || count != 1 {
		t.Fatal("應寫入完整首演池")
	}
}

func TestSilverDirectDebutEndToEndVariants(t *testing.T) {
	stubSilverSleep(t)
	s, h := testServer(t)
	tLim, tStd, tMot, tSMot, tDeb := silverFakeValue(), silverFakeValue(), silverFakeValue(), silverFakeValue(), silverFakeValue()+"%2B="
	input := "\xEF\xBB\xBF999|976|2001:" + tLim + "|1001:" + tStd + "|3001:" + tMot + "|1002:" + tSMot + "|4001:" + tDeb
	client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
		auth := r.Header.Get("Authorization")
		q := r.URL.Query()
		switch auth {
		case "Bearer " + tLim:
			return silverReply(200, `{"code":0,"data":[]}`), nil
		case "Bearer " + tStd:
			return silverReply(200, `{"code":-7399,"desc":"gacha_login_expired"}`), nil
		case "Bearer " + tMot:
			return silverReply(200, `{"code":0,"data":{"total_page":0}}`), nil
		case "Bearer " + tSMot:
			return silverReply(200, `{"code":0,"data":{"page":0,"total_page":0,"list":[]}}`), nil
		case "Bearer " + tDeb:
			switch q.Get("page") {
			case "1":
				return silverReply(200, `{"code":0,"data":{"total_page":2,"next_cursor":"c2","log_data":[{"item_name":"Rex","pool_type_name":"新幕啟程","level":3,"date":"2026/12/19 10:00"}]}}`), nil
			case "2":
				if q.Get("cursor") != "c2" {
					t.Fatal("缺少第二頁游標")
				}
				return silverReply(200, `{"code":0,"data":{"page":2,"total_page":0,"list":[{"item_name":"Mystery","pool_type_name":"Debut Performance","level":0,"date":"2026-12-18T09:05:00+08:00"}]}}`), nil
			}
		}
		return silverReply(400, ""), nil
	}))
	result, err := s.readSilver(httptest.NewRequest("POST", silverDirectPath, strings.NewReader(input)), client)
	if err != nil {
		t.Fatalf("五池混合匯入不應失敗: %v", err)
	}
	raw, _ := json.Marshal(result)
	if !bytes.Contains(raw, []byte(`"failures":1`)) || !bytes.Contains(raw, []byte("代碼 -7399")) || !bytes.Contains(raw, []byte("讀取 2/2 頁，收到 2 筆，解析 2 筆，新增 2 筆")) {
		t.Fatalf("五池診斷不符: %s", raw)
	}
	for _, secret := range []string{tLim, tStd, tMot, tSMot, tDeb} {
		if bytes.Contains(raw, []byte(secret)) {
			t.Fatal("回應不可含授權值")
		}
	}
	// 驗證帳號、統計與紀錄 API 皆可正確讀到首演資料。
	wAcc := getAPI(h, "/api/accounts", s.secret)
	var accs []Account
	if wAcc.Code != 200 || json.Unmarshal(wAcc.Body.Bytes(), &accs) != nil || len(accs) != 1 || accs[0].UID != "SP-976-999" || accs[0].PullCount != 2 {
		t.Fatalf("帳號查詢不符: %d %s", wAcc.Code, wAcc.Body)
	}
	wStats := getAPI(h, fmt.Sprintf("/api/stats/%d", accs[0].ID), s.secret)
	var stats []PoolStats
	if wStats.Code != 200 || json.Unmarshal(wStats.Body.Bytes(), &stats) != nil || len(stats) != 1 || stats[0].PoolType != "debut" || stats[0].Name != "首演" || stats[0].Total != 2 || stats[0].Six != 1 || stats[0].Four != 1 {
		t.Fatalf("統計 API 不符: %d %s", wStats.Code, wStats.Body)
	}
	wRec := getAPI(h, fmt.Sprintf("/api/records/%d", accs[0].ID), s.secret)
	var recs []struct {
		PoolType, PoolName, Name, GachaTs string
		Rarity                            int
	}
	if wRec.Code != 200 || json.Unmarshal(wRec.Body.Bytes(), &recs) != nil || len(recs) != 2 || recs[0].Name != "Rex" || recs[1].Name != "Mystery" || recs[0].PoolType != "debut" {
		t.Fatalf("紀錄 API 不符: %d %s", wRec.Code, wRec.Body)
	}
	// 重跑首演確認去重且不衝突。
	res2, err := s.readSilver(httptest.NewRequest("POST", silverDirectPath+"?pool=debut", strings.NewReader(input)), client)
	if err != nil {
		t.Fatalf("重複匯入失敗: %v", err)
	}
	raw2, _ := json.Marshal(res2)
	if !bytes.Contains(raw2, []byte("新增 0 筆，重複 2 筆。全部已匯入。")) {
		t.Fatalf("重複匯入診斷不符: %s", raw2)
	}
}

func TestSilverDirectSafeKeyDiagnostics(t *testing.T) {
	var buffer bytes.Buffer
	old := log.Writer()
	log.SetOutput(&buffer)
	defer log.SetOutput(old)

	secretVal := "SENSITIVE_VALUE_DO_NOT_LEAK"
	secretCookie := "session_cookie_xyz987"
	secretURL := "https://private.example/secret?a=1"
	secretUID := "UID_9876543210"

	cases := []struct {
		name      string
		body      string
		wantSub   string
		forbidSub []string
	}{
		{
			name:      "unknown-row-keys",
			body:      fmt.Sprintf(`{"code":0,"data":{"total_page":1,"log_data":[{"mystery_name":"%s","mystery_star":5,"cookie":"%s","url":"%s","uid":"%s","9876543210":"numkey","https://bad.key":"urlkey"}]}}`, secretVal, secretCookie, secretURL, secretUID),
			wantSub:   "keys=[<redacted>, <redacted>, cookie, mystery_name, mystery_star, uid, url]",
			forbidSub: []string{secretVal, secretCookie, secretURL, secretUID, "9876543210", "https://bad.key", "numkey", "urlkey"},
		},
		{
			name:      "bad-date-shows-keys-only",
			body:      fmt.Sprintf(`{"code":0,"data":{"total_page":1,"list":[{"item_name":"%s","level":3,"date":"NOT_A_DATE_SECRET","extra_flag":true}]}}`, secretVal),
			wantSub:   "keys=[date, extra_flag, item_name, level]",
			forbidSub: []string{secretVal, "NOT_A_DATE_SECRET"},
		},
		{
			name:      "missing-array-shows-data-keys",
			body:      fmt.Sprintf(`{"code":0,"data":{"total_page":2,"mystery_rows":["%s"]}}`, secretVal),
			wantSub:   "keys=[mystery_rows, total_page]",
			forbidSub: []string{secretVal},
		},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			s, _ := testServer(t)
			buffer.Reset()
			tok := silverFakeValue()
			client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
				return silverReply(200, tc.body), nil
			}))
			_, err := s.readSilver(httptest.NewRequest("POST", silverDirectPath, strings.NewReader("12345|976|2001:"+tok)), client)
			if err == nil {
				t.Fatalf("%s 預期解析失敗並回傳安全診斷", tc.name)
			}
			for _, out := range []string{err.Error(), buffer.String()} {
				if !strings.Contains(out, tc.wantSub) {
					t.Fatalf("%s 缺少預期的欄位名稱清單 %q，實際：%s", tc.name, tc.wantSub, out)
				}
				if strings.Contains(out, tok) || strings.Contains(out, "SP-976-12345") || strings.Contains(out, "Bearer ") {
					t.Fatalf("%s 不得外洩憑證或 UID：%s", tc.name, out)
				}
				for _, bad := range tc.forbidSub {
					if strings.Contains(out, bad) {
						t.Fatalf("%s 不得輸出敏感值 %q：%s", tc.name, bad, out)
					}
				}
			}
		})
	}
}

func TestSilverDirectEndToEndMultiPoolTenPerPageAndFluctuatingTotal(t *testing.T) {
	stubSilverSleep(t)

	s, h := testServer(t)
	tLim, tStd, tMot, tSMot, tDeb := silverFakeValue(), silverFakeValue(), silverFakeValue(), silverFakeValue(), silverFakeValue()
	input := "\xEF\xBB\xBF88801|976|2001:" + tLim + "|1001:" + tStd + "|3001:" + tMot + "|1002:" + tSMot + "|4001:" + tDeb

	// 幫限時劇目產生每頁 10 筆（共 3 頁 = 30 筆，第 1 頁回 total_page=14，後續頁 total_page 浮動且第 4 頁回空陣列）。
	buildLimitedPage := func(page int) string {
		var items []string
		for i := 0; i < 10; i++ {
			idx := (page-1)*10 + i
			lv := 0
			switch idx {
			case 2:
				lv = 4 // 最新起第 3 筆為 5★ UP -> 反轉後 sinceFeatured 應為 2
			case 15:
				lv = 3 // 5★ 非限定
			case 5, 11, 22:
				lv = 1 // 4★
			}
			sec := 59 - idx
			if sec < 0 {
				sec = 0
			}
			items = append(items, fmt.Sprintf(
				`{"item_type_name":"Character","item_name":"LimItem-%02d","level":%d,"pool_type_name":"Limited-Time Repertoire","date":"2026-12-%02d 12:00:%02d"}`,
				idx+1, lv, 20-page, sec,
			))
		}
		return strings.Join(items, ",")
	}

	// 幫固定劇目產生使用欄位別名與多種日期格式的兩頁（page 1 有 10 筆、page 2 有 5 筆，不帶 next_cursor 走頁碼續讀）。
	buildStandardPage1 := func() string {
		dates := []string{
			`"2026/12/19 9:5:3 +08:00"`,
			`"12/19/2026 02:30:00 PM"`,
			`1766100000`,
			`1766099000000`,
			`"2026-12-19 08:00:00 (UTC+8)"`,
			`"Dec 19, 2026 07:30:00"`,
			`"2026年12月19日 07時00分00秒"`,
			`"20261219063000"`,
			`"2026-12-19T06:00:00Z"`,
			`"2026-12-19"`,
		}
		var items []string
		for i := 0; i < 10; i++ {
			rarity := 3
			if i == 0 {
				rarity = 5
			} else if i == 3 {
				rarity = 4
			}
			items = append(items, fmt.Sprintf(`{"name":"StdItem-%02d","rarity":"%d★","create_time":%s}`, i+1, rarity, dates[i]))
		}
		return strings.Join(items, ",")
	}
	buildStandardPage2 := func() string {
		var items []string
		for i := 0; i < 5; i++ {
			items = append(items, fmt.Sprintf(`{"item":{"name":"StdOld-%02d","star":3},"timestamp":"176600000%d"}`, i+1, 5-i))
		}
		return strings.Join(items, ",")
	}

	// 幫限時獨白產生 10 筆，使用字串色階（normal/purple/purple_up/yellow/yellow_up）與嚴格遞增原生 seq_id。
	buildMotivePage1 := func() string {
		levels := []string{"normal", "purple", "yellow_up", "normal", "purple_up", "normal", "yellow", "normal", "normal", "normal"}
		var items []string
		for i, lv := range levels {
			items = append(items, fmt.Sprintf(
				`{"seq_id":%d,"item_name":"MotItem-%02d","level":"%s","pool_type_name":"3001","date":"2026-12-18 10:00:%02d"}`,
				5000-i, i+1, lv, 50-i,
			))
		}
		return strings.Join(items, ",")
	}

	// 幫首演產生 10 筆，帶 page=0（頁碼偏移）與同十連內時間微幅亂序。
	buildDebutPage1 := func() string {
		var items []string
		for i := 0; i < 10; i++ {
			lv := "0"
			if i == 4 {
				lv = "3"
			}
			// 刻意讓第 2 筆比第 1 筆晚 1 秒，驗證直讀不因同十連微幅時間抖動而放棄整池。
			sec := 30 - i
			if i == 1 {
				sec = 31
			}
			items = append(items, fmt.Sprintf(
				`{"item_name":"DebItem-%02d","level":%s,"pool_type_name":"Debut Performance","date":"2026-12-17 09:00:%02d"}`,
				i+1, lv, sec,
			))
		}
		return strings.Join(items, ",")
	}

	client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
		auth := r.Header.Get("Authorization")
		q := r.URL.Query()
		switch auth {
		case "Bearer " + tLim:
			switch q.Get("page") {
			case "1":
				return silverReply(200, "\xEF\xBB\xBF"+`{"code":0,"data":{"page":1,"total_page":14,"next_cursor":"c2","log_data":[`+buildLimitedPage(1)+`]}}`), nil
			case "2":
				if q.Get("cursor") != "c2" {
					t.Fatalf("限時劇目第 2 頁游標不符: %q", q.Get("cursor"))
				}
				return silverReply(200, `{"code":0,"data":{"page":2,"total_page":12,"next_cursor":"c3","log_data":[`+buildLimitedPage(2)+`]}}`), nil
			case "3":
				if q.Get("cursor") != "c3" {
					t.Fatalf("限時劇目第 3 頁游標不符: %q", q.Get("cursor"))
				}
				return silverReply(200, `{"code":0,"data":{"page":3,"total_page":0,"next_cursor":"c4","log_data":[`+buildLimitedPage(3)+`]}}`), nil
			case "4":
				return silverReply(200, `{"code":0,"data":{"page":4,"total_page":15,"log_data":[]}}`), nil
			}
		case "Bearer " + tStd:
			switch q.Get("page") {
			case "1":
				return silverReply(200, `{"code":"0","data":{"total_page":2,"list":[`+buildStandardPage1()+`]}}`), nil
			case "2":
				return silverReply(200, `{"code":"0","data":{"total_page":1,"list":[`+buildStandardPage2()+`]}}`), nil
			}
		case "Bearer " + tMot:
			return silverReply(200, `{"code":0,"data":{"total_page":1,"log_data":[`+buildMotivePage1()+`]}}`), nil
		case "Bearer " + tSMot:
			return silverReply(200, `{"code":0,"data":[]}`), nil
		case "Bearer " + tDeb:
			return silverReply(200, `{"code":0,"data":{"page":0,"total_page":1,"log_data":[`+buildDebutPage1()+`]}}`), nil
		}
		return silverReply(400, ""), nil
	}))

	result, err := s.readSilver(httptest.NewRequest("POST", silverDirectPath, strings.NewReader(input)), client)
	if err != nil {
		t.Fatalf("五池端到端直讀不應失敗: %v", err)
	}
	raw, _ := json.Marshal(result)
	if !bytes.Contains(raw, []byte(`"failures":0`)) || !bytes.Contains(raw, []byte(`"silverpalace":65`)) {
		t.Fatalf("端到端匯入筆數或失敗數不符: %s", raw)
	}
	if !bytes.Contains(raw, []byte("限時劇目（HTTP 200）讀取 4/14 頁，收到 30 筆，解析 30 筆，新增 30 筆，重複 0 筆。第 4 頁無更多資料")) {
		t.Fatalf("限時劇目摘要不符: %s", raw)
	}
	if !bytes.Contains(raw, []byte("固定獨白（HTTP 200）讀取 1 頁，收到 0 筆，解析 0 筆，新增 0 筆，重複 0 筆。官方回傳空清單")) {
		t.Fatalf("固定獨白空池摘要不符: %s", raw)
	}
	for _, secret := range []string{tLim, tStd, tMot, tSMot, tDeb} {
		if bytes.Contains(raw, []byte(secret)) {
			t.Fatal("回應不可含授權值")
		}
	}

	// 驗證帳號 API
	wAcc := getAPI(h, "/api/accounts", s.secret)
	var accs []Account
	if wAcc.Code != 200 || json.Unmarshal(wAcc.Body.Bytes(), &accs) != nil || len(accs) != 1 || accs[0].UID != "SP-976-88801" || accs[0].PullCount != 65 {
		t.Fatalf("帳號 API 不符: %d %s", wAcc.Code, wAcc.Body)
	}

	// 驗證統計 API（4 個有紀錄的卡池都必須正確出現）
	wStats := getAPI(h, fmt.Sprintf("/api/stats/%d", accs[0].ID), s.secret)
	var stats []PoolStats
	if wStats.Code != 200 || json.Unmarshal(wStats.Body.Bytes(), &stats) != nil || len(stats) != 4 {
		t.Fatalf("統計 API 不符: %d %s", wStats.Code, wStats.Body)
	}
	byPool := map[string]PoolStats{}
	for _, st := range stats {
		byPool[st.PoolType] = st
	}
	if st := byPool["limited"]; st.Total != 30 || st.Six != 2 || st.Five != 3 || st.Four != 25 || st.Pity != 2 || st.SinceFeatured == nil || *st.SinceFeatured != 2 {
		t.Fatalf("限時劇目統計不符: %+v", st)
	}
	if st := byPool["standard"]; st.Total != 15 || st.Six != 1 || st.Five != 1 || st.Four != 13 || st.Pity != 0 {
		t.Fatalf("固定劇目統計不符: %+v", st)
	}
	if st := byPool["motive"]; st.Total != 10 || st.Six != 2 || st.Five != 2 || st.Four != 6 || st.Pity != 2 || st.SinceFeatured == nil || *st.SinceFeatured != 2 {
		t.Fatalf("限時獨白統計不符: %+v", st)
	}
	if st := byPool["debut"]; st.Total != 10 || st.Six != 1 || st.Five != 0 || st.Four != 9 || st.Pity != 4 {
		t.Fatalf("首演統計不符: %+v", st)
	}

	// 驗證紀錄 API 看得到全部 65 筆且包含各池明細
	wRec := getAPI(h, fmt.Sprintf("/api/records/%d", accs[0].ID), s.secret)
	var recs []struct {
		PoolType, PoolName, Name, GachaTs, SeqID string
		Rarity                                   int
	}
	if wRec.Code != 200 || json.Unmarshal(wRec.Body.Bytes(), &recs) != nil || len(recs) != 65 {
		t.Fatalf("紀錄 API 筆數不符: %d len=%d %s", wRec.Code, len(recs), wRec.Body)
	}
	foundNames := map[string]bool{}
	for _, r := range recs {
		foundNames[r.Name] = true
	}
	for _, want := range []string{"LimItem-01", "LimItem-30", "StdItem-01", "StdOld-05", "MotItem-01", "DebItem-05"} {
		if !foundNames[want] {
			t.Fatalf("紀錄 API 缺少預期項目 %q", want)
		}
	}

	// 重跑全部卡池驗證去重不衝突
	res2, err := s.readSilver(httptest.NewRequest("POST", silverDirectPath, strings.NewReader(input)), client)
	if err != nil {
		t.Fatalf("重複匯入不應失敗: %v", err)
	}
	raw2, _ := json.Marshal(res2)
	if !bytes.Contains(raw2, []byte(`"failures":0`)) || !bytes.Contains(raw2, []byte(`"skipped":{"silverpalace":65}`)) {
		t.Fatalf("重複匯入去重不符: %s", raw2)
	}
}

func TestSilverDirectRateLimit429RetryAndRetryAfter(t *testing.T) {
	t.Run("exponential-backoff-recovers", func(t *testing.T) {
		slept := stubSilverSleep(t)
		s, h := testServer(t)
		tok := silverFakeValue()
		p2Attempts := 0
		client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
			if r.URL.Query().Get("page") == "1" {
				return silverReply(200, `{"code":0,"data":{"total_page":2,"next_cursor":"c2","log_data":[{"item_name":"NewPull","level":4,"pool_type_name":"Limited-Time Repertoire","date":"2026-12-19 10:00:00"}]}}`), nil
			}
			p2Attempts++
			if p2Attempts <= 3 {
				return silverReply(429, "rate_limited_secret_"+tok), nil
			}
			return silverReply(200, `{"code":0,"data":{"page":2,"total_page":2,"log_data":[{"item_name":"OldPull","level":0,"pool_type_name":"Limited-Time Repertoire","date":"2026-12-18 10:00:00"}]}}`), nil
		}))
		result, err := s.readSilver(httptest.NewRequest("POST", silverDirectPath, strings.NewReader("555|976|2001:"+tok)), client)
		if err != nil {
			t.Fatalf("429 退避重試後應成功: %v", err)
		}
		wantSleeps := []time.Duration{
			silverRateLimit.PageDelay,
			1 * time.Second,
			2 * time.Second,
			4 * time.Second,
		}
		if !slices.Equal(*slept, wantSleeps) {
			t.Fatalf("等待序列不符: got=%v want=%v", *slept, wantSleeps)
		}
		raw, _ := json.Marshal(result)
		if !bytes.Contains(raw, []byte("遇限流已自動重試 3 次")) || !bytes.Contains(raw, []byte(`"silverpalace":2`)) || bytes.Contains(raw, []byte(tok)) {
			t.Fatalf("重試成功摘要或遮蔽不符: %s", raw)
		}
		wAcc := getAPI(h, "/api/accounts", s.secret)
		var accs []Account
		if wAcc.Code != 200 || json.Unmarshal(wAcc.Body.Bytes(), &accs) != nil || len(accs) != 1 || accs[0].PullCount != 2 {
			t.Fatalf("寫入帳號筆數不符: %d %s", wAcc.Code, wAcc.Body)
		}
	})

	t.Run("respects-retry-after-seconds-date-and-cap", func(t *testing.T) {
		slept := stubSilverSleep(t)
		fixedNow := time.Date(2026, 12, 20, 12, 0, 0, 0, time.UTC)
		oldNow := silverNow
		silverNow = func() time.Time { return fixedNow }
		t.Cleanup(func() { silverNow = oldNow })

		s, _ := testServer(t)
		tok := silverFakeValue()
		attempt := 0
		client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
			attempt++
			switch attempt {
			case 1:
				resp := silverReply(429, "secret-body-"+tok)
				resp.Header.Set("Retry-After", "3")
				return resp, nil
			case 2:
				resp := silverReply(429, "secret-body-"+tok)
				resp.Header.Set("Retry-After", fixedNow.Add(5*time.Second).Format(http.TimeFormat))
				return resp, nil
			case 3:
				resp := silverReply(429, "secret-body-"+tok)
				resp.Header.Set("Retry-After", "999")
				return resp, nil
			default:
				return silverReply(200, `{"code":0,"data":{"total_page":1,"log_data":[{"item_name":"AfterWait","level":3,"pool_type_name":"Debut Performance","date":"2026-12-19 10:00:00"}]}}`), nil
			}
		}))
		result, err := s.readSilver(httptest.NewRequest("POST", silverDirectPath, strings.NewReader("556|976|4001:"+tok)), client)
		if err != nil {
			t.Fatalf("尊重 Retry-After 後應成功: %v", err)
		}
		wantSleeps := []time.Duration{3 * time.Second, 5 * time.Second, silverRateLimit.MaxRetryAfter}
		if !slices.Equal(*slept, wantSleeps) {
			t.Fatalf("Retry-After 等待時間不符: got=%v want=%v", *slept, wantSleeps)
		}
		raw, _ := json.Marshal(result)
		if !bytes.Contains(raw, []byte(`"silverpalace":1`)) || bytes.Contains(raw, []byte(tok)) || bytes.Contains(raw, []byte("secret-body")) {
			t.Fatalf("結果或遮蔽不符: %s", raw)
		}
	})

	t.Run("sequential-pacing-between-pages-and-pools", func(t *testing.T) {
		slept := stubSilverSleep(t)
		s, _ := testServer(t)
		t1, t2 := silverFakeValue(), silverFakeValue()
		var inFlight, maxInFlight atomic.Int32
		client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
			cur := inFlight.Add(1)
			defer inFlight.Add(-1)
			for {
				prev := maxInFlight.Load()
				if cur <= prev || maxInFlight.CompareAndSwap(prev, cur) {
					break
				}
			}
			page := r.URL.Query().Get("page")
			if page == "1" {
				return silverReply(200, `{"code":0,"data":{"total_page":2,"next_cursor":"n2","log_data":[{"item_name":"P1","level":0,"date":"2026-12-19 10:00:00"}]}}`), nil
			}
			return silverReply(200, `{"code":0,"data":{"page":2,"total_page":2,"log_data":[{"item_name":"P2","level":1,"date":"2026-12-18 10:00:00"}]}}`), nil
		}))
		_, err := s.readSilver(httptest.NewRequest("POST", silverDirectPath, strings.NewReader("557|976|2001:"+t1+"|1001:"+t2)), client)
		if err != nil {
			t.Fatalf("循序多池不應失敗: %v", err)
		}
		if maxInFlight.Load() != 1 {
			t.Fatalf("必須循序不可並發: maxInFlight=%d", maxInFlight.Load())
		}
		wantSleeps := []time.Duration{
			silverRateLimit.PageDelay,
			silverRateLimit.PoolDelay,
			silverRateLimit.PageDelay,
		}
		if !slices.Equal(*slept, wantSleeps) {
			t.Fatalf("頁間與池間節流間隔不符: got=%v want=%v", *slept, wantSleeps)
		}
	})

	t.Run("partial-429-exhausted-keeps-succeeded-and-allows-single-pool-retry", func(t *testing.T) {
		slept := stubSilverSleep(t)
		s, h := testServer(t)
		tLim, tStd, tDeb := silverFakeValue(), silverFakeValue(), silverFakeValue()
		input := "558|976|2001:" + tLim + "|1001:" + tStd + "|4001:" + tDeb
		stdAlways429 := true
		stdRetryCount := 0
		client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
			switch r.Header.Get("Authorization") {
			case "Bearer " + tLim:
				return silverReply(200, `{"code":0,"data":{"total_page":1,"log_data":[{"item_name":"LimWin","level":4,"pool_type_name":"Limited-Time Repertoire","date":"2026-12-19 10:00:00"}]}}`), nil
			case "Bearer " + tStd:
				if stdAlways429 {
					return silverReply(429, "still-busy-"+tStd), nil
				}
				stdRetryCount++
				if stdRetryCount == 1 {
					resp := silverReply(429, "retry-once")
					resp.Header.Set("Retry-After", "2")
					return resp, nil
				}
				if r.URL.Query().Get("page") == "1" {
					return silverReply(200, `{"code":0,"data":{"total_page":2,"next_cursor":"s2","log_data":[{"item_name":"Std1","level":1,"pool_type_name":"Standard Repertoire","date":"2026-12-19 09:00:00"}]}}`), nil
				}
				return silverReply(200, `{"code":0,"data":{"page":2,"total_page":2,"log_data":[{"item_name":"Std2","level":0,"pool_type_name":"Standard Repertoire","date":"2026-12-18 09:00:00"}]}}`), nil
			case "Bearer " + tDeb:
				return silverReply(200, `{"code":0,"data":{"total_page":1,"log_data":[{"item_name":"DebWin","level":3,"pool_type_name":"Debut Performance","date":"2026-12-17 09:00:00"}]}}`), nil
			}
			return silverReply(400, ""), nil
		}))

		result, err := s.readSilver(httptest.NewRequest("POST", silverDirectPath, strings.NewReader(input)), client)
		if err != nil {
			t.Fatalf("部分池成功不應整體失敗: %v", err)
		}
		raw, _ := json.Marshal(result)
		if !bytes.Contains(raw, []byte(`"failures":1`)) ||
			!bytes.Contains(raw, []byte(`"succeededPools":["限時劇目","首演"]`)) ||
			!bytes.Contains(raw, []byte(`"failedPools":["固定劇目"]`)) ||
			!bytes.Contains(raw, []byte("卡池結果彙整｜成功：限時劇目、首演；仍需重試：固定劇目")) {
			t.Fatalf("部分失敗彙整不符: %s", raw)
		}
		for _, secret := range []string{tLim, tStd, tDeb} {
			if bytes.Contains(raw, []byte(secret)) {
				t.Fatal("回傳不得含授權值")
			}
		}

		// 確認成功兩池已寫入並可查到統計。
		wAcc := getAPI(h, "/api/accounts", s.secret)
		var accs []Account
		if wAcc.Code != 200 || json.Unmarshal(wAcc.Body.Bytes(), &accs) != nil || len(accs) != 1 || accs[0].PullCount != 2 {
			t.Fatalf("部分成功後帳號筆數不符: %d %s", wAcc.Code, wAcc.Body)
		}

		// 單獨重試失敗的固定劇目，確認走同一套 Retry-After 與頁間節流並成功補齊。
		*slept = nil
		stdAlways429 = false
		resRetry, err := s.readSilver(httptest.NewRequest("POST", silverDirectPath+"?pool=standard", strings.NewReader(input)), client)
		if err != nil {
			t.Fatalf("單池重試失敗: %v", err)
		}
		wantRetrySleeps := []time.Duration{2 * time.Second, silverRateLimit.PageDelay}
		if !slices.Equal(*slept, wantRetrySleeps) {
			t.Fatalf("單池重試限速/退避不符: got=%v want=%v", *slept, wantRetrySleeps)
		}
		rawRetry, _ := json.Marshal(resRetry)
		if !bytes.Contains(rawRetry, []byte(`"failures":0`)) || !bytes.Contains(rawRetry, []byte(`"silverpalace":2`)) {
			t.Fatalf("單池重試結果不符: %s", rawRetry)
		}
		wStats := getAPI(h, fmt.Sprintf("/api/stats/%d", accs[0].ID), s.secret)
		var stats []PoolStats
		if wStats.Code != 200 || json.Unmarshal(wStats.Body.Bytes(), &stats) != nil || len(stats) != 3 {
			t.Fatalf("補齊後應有 3 池統計: %d %s", wStats.Code, wStats.Body)
		}
	})

	t.Run("cancel-during-429-wait", func(t *testing.T) {
		oldSleep := silverSleep
		ctx, cancel := context.WithCancel(context.Background())
		silverSleep = func(c context.Context, d time.Duration) error {
			cancel()
			return c.Err()
		}
		t.Cleanup(func() { silverSleep = oldSleep })

		s, _ := testServer(t)
		tok := silverFakeValue()
		client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
			return silverReply(429, tok), nil
		}))
		req := httptest.NewRequest("POST", silverDirectPath, strings.NewReader("559|976|2001:"+tok)).WithContext(ctx)
		_, err := s.readSilver(req, client)
		if err == nil || !strings.Contains(err.Error(), "查詢中止") || strings.Contains(err.Error(), tok) {
			t.Fatalf("取消等待應安全中止且不外洩憑證: %v", err)
		}
	})
}
