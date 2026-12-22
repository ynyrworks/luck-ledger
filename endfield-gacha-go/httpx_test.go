package main

import (
	"errors"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

const fakeToken = "test-token-not-real"

// noSleep 替換等候函式並記錄各次等候時間。
func noSleep(t *testing.T) *[]time.Duration {
	var got []time.Duration
	old := sleepFn
	sleepFn = func(d time.Duration) { got = append(got, d) }
	t.Cleanup(func() { sleepFn = old })
	return &got
}

func useServer(t *testing.T, h http.HandlerFunc) {
	ts := httptest.NewServer(h)
	old := gachaBaseURL
	gachaBaseURL = func(string) string { return ts.URL }
	t.Cleanup(func() { gachaBaseURL = old; ts.Close() })
}

func newTestClient() *gachaClient {
	return &gachaClient{provider: "gryphline", serverID: "3", token: fakeToken, confirmed: true}
}

func TestBackoffDelay(t *testing.T) {
	want := []time.Duration{200, 400, 800, 1600, 3200, 5000, 5000}
	for i, w := range want {
		if got := backoffDelay(i + 1); got != w*time.Millisecond {
			t.Errorf("attempt %d: got %v want %v", i+1, got, w*time.Millisecond)
		}
	}
	if backoffDelay(1000) != backoffMax {
		t.Error("應不超過上限")
	}
}

func TestRetryThenSuccess(t *testing.T) {
	sl := noSleep(t)
	var n int32
	useServer(t, func(w http.ResponseWriter, r *http.Request) {
		if atomic.AddInt32(&n, 1) < 3 {
			w.WriteHeader(500)
			return
		}
		w.Write([]byte(`{"code":0,"data":{"list":[],"hasMore":false}}`))
	})
	var d pageData
	if err := newTestClient().get("/x", nil, &d); err != nil {
		t.Fatal(err)
	}
	if n != 3 || len(*sl) != 2 || (*sl)[0] != 200*time.Millisecond || (*sl)[1] != 400*time.Millisecond {
		t.Errorf("n=%d sleeps=%v", n, *sl)
	}
}

func TestRetryExhausted(t *testing.T) {
	noSleep(t)
	var n int32
	useServer(t, func(w http.ResponseWriter, r *http.Request) {
		atomic.AddInt32(&n, 1)
		w.Write([]byte(`{"code":500,"msg":"boom"}`))
	})
	var d pageData
	err := newTestClient().get("/x", nil, &d)
	if err == nil || !strings.Contains(err.Error(), "boom") {
		t.Fatalf("err=%v", err)
	}
	if n != 5 {
		t.Errorf("請求次數 %d，應為 5", n)
	}
}

func TestNetworkErrorRetriesFive(t *testing.T) {
	sl := noSleep(t)
	ts := httptest.NewServer(http.NotFoundHandler())
	url := ts.URL
	ts.Close() // 連線失敗
	old := gachaBaseURL
	gachaBaseURL = func(string) string { return url }
	defer func() { gachaBaseURL = old }()
	var d pageData
	err := newTestClient().get("/x", nil, &d)
	if err == nil {
		t.Fatal("應失敗")
	}
	if len(*sl) != 4 {
		t.Errorf("等候 %d 次，應為 4", len(*sl))
	}
	if strings.Contains(err.Error(), fakeToken) || strings.Contains(err.Error(), "token=") {
		t.Errorf("錯誤訊息洩漏 token：%v", err)
	}
}

func TestTokenExpiredNoRetry(t *testing.T) {
	noSleep(t)
	var n int32
	useServer(t, func(w http.ResponseWriter, r *http.Request) {
		atomic.AddInt32(&n, 1)
		w.Write([]byte(`{"code":40100,"msg":"expired"}`))
	})
	var d pageData
	err := newTestClient().get("/x", nil, &d)
	if !errors.Is(err, ErrTokenExpired) || n != 1 {
		t.Errorf("err=%v n=%d", err, n)
	}
}

func Test429TooFrequent(t *testing.T) {
	noSleep(t)
	var n int32
	useServer(t, func(w http.ResponseWriter, r *http.Request) {
		atomic.AddInt32(&n, 1)
		w.WriteHeader(429)
	})
	var d pageData
	err := newTestClient().get("/x", nil, &d)
	if !errors.Is(err, ErrTooFrequent) || n != 5 {
		t.Errorf("err=%v n=%d", err, n)
	}
}

func TestCustomClassifier(t *testing.T) {
	noSleep(t)
	var n int32
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		atomic.AddInt32(&n, 1)
		w.Write([]byte(`-110`))
	}))
	defer ts.Close()
	_, _, err := doRequest("GET", ts.URL, nil, nil, func(int, []byte) error { return ErrTooFrequent })
	if !errors.Is(err, ErrTooFrequent) || n != 5 {
		t.Errorf("err=%v n=%d", err, n)
	}
}

func TestNoProxy(t *testing.T) {
	var hit int32
	proxy := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		atomic.AddInt32(&hit, 1)
	}))
	defer proxy.Close()
	t.Setenv("HTTP_PROXY", proxy.URL)
	t.Setenv("HTTPS_PROXY", proxy.URL)
	t.Setenv("http_proxy", proxy.URL)
	t.Setenv("https_proxy", proxy.URL)
	target := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Write([]byte("ok"))
	}))
	defer target.Close()
	c := newHTTPClient()
	if c.Transport.(*http.Transport).Proxy != nil || httpClient.Transport.(*http.Transport).Proxy != nil {
		t.Fatal("Proxy 應為 nil")
	}
	if c.Timeout != 20*time.Second {
		t.Error("Timeout 應為 20 秒")
	}
	resp, err := c.Get(target.URL)
	if err != nil {
		t.Fatal(err)
	}
	resp.Body.Close()
	if hit != 0 {
		t.Error("請求不應經過代理")
	}
}

func TestConfirmServerOnce(t *testing.T) {
	noSleep(t)
	var n int32
	useServer(t, func(w http.ResponseWriter, r *http.Request) {
		atomic.AddInt32(&n, 1)
		w.Write([]byte(`{"code":40100}`))
	})
	oldU8 := u8BaseURL
	u8BaseURL = func(string) string { return "http://127.0.0.1:1" } // 連線失敗，不連外網
	defer func() { u8BaseURL = oldU8 }()
	c := newTestClient()
	c.confirmed = false
	var d pageData
	if err := c.get("/x", nil, &d); !errors.Is(err, ErrTokenExpired) {
		t.Errorf("err=%v", err)
	}
	if n > 2 {
		t.Errorf("請求 %d 次，疑似迴圈", n)
	}
}

// doHG 路徑：錯誤字串不得含 token（URL query 與 body 兩處）。
func hgTestURL(ts *httptest.Server) string { return ts.URL + "/x?token=" + fakeToken + "&a=1" }

func hgBody() map[string]any { return map[string]any{"token": fakeToken + "/body+=", "k": "v"} }

func assertNoToken(t *testing.T, err error) {
	t.Helper()
	if err == nil {
		t.Fatal("應回傳錯誤")
	}
	for _, s := range []string{fakeToken, fakeToken + "/body+=", "body%2B%3D"} {
		if strings.Contains(err.Error(), s) {
			t.Errorf("錯誤字串外洩 %q：%v", s, err)
		}
	}
}

func TestDoHGBusinessErrorRedacted(t *testing.T) {
	noSleep(t)
	var n int32
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		atomic.AddInt32(&n, 1)
		w.Write([]byte(`{"status":1,"msg":"bad ` + fakeToken + ` and ` + fakeToken + `/body+= end"}`))
	}))
	defer ts.Close()
	err := doHG("POST", hgTestURL(ts), hgBody(), nil)
	assertNoToken(t, err)
	if !strings.Contains(err.Error(), "***") || n != 1 {
		t.Errorf("err=%v n=%d（業務錯誤不應重試）", err, n)
	}
}

func TestDoHGRetry5xxThenSuccess(t *testing.T) {
	sl := noSleep(t)
	var n int32
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if atomic.AddInt32(&n, 1) < 3 {
			w.WriteHeader(502)
			return
		}
		w.Write([]byte(`{"status":0,"data":{"a":"b"}}`))
	}))
	defer ts.Close()
	var d map[string]string
	if err := doHG("POST", hgTestURL(ts), hgBody(), &d); err != nil {
		t.Fatal(err)
	}
	if n != 3 || len(*sl) != 2 || d["a"] != "b" {
		t.Errorf("n=%d sleeps=%v d=%v", n, *sl, d)
	}
}

func TestDoHG429(t *testing.T) {
	noSleep(t)
	var n int32
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		atomic.AddInt32(&n, 1)
		w.WriteHeader(429)
	}))
	defer ts.Close()
	err := doHG("POST", hgTestURL(ts), hgBody(), nil)
	if !errors.Is(err, ErrTooFrequent) || n != 5 {
		t.Fatalf("err=%v n=%d", err, n)
	}
	assertNoToken(t, err)
}

func TestDoHGConnectionClosed(t *testing.T) {
	noSleep(t)
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {}))
	u := hgTestURL(ts)
	ts.Close()
	err := doHG("POST", u, hgBody(), nil)
	assertNoToken(t, err)
	if strings.Contains(err.Error(), "?token") {
		t.Errorf("不應含完整 URL：%v", err)
	}
}
