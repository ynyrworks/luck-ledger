package main

import (
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"testing"
)

// 僅替換上游，瀏覽器仍走本機授權、SQLite 和真正的統計與紀錄 API。
func TestSilverBrowser(t *testing.T) {
	if os.Getenv("SILVER_BROWSER_TEST") != "1" {
		t.Skip("需安裝 Chrome 及 playwright-core")
	}
	stubSilverSleep(t)
	s, h := testServer(t)
	rt := silverFixture(func(r *http.Request) (*http.Response, error) {
		auth := r.Header.Get("Authorization")
		switch {
		case auth == "Bearer expired-token":
			return silverReply(200, `{"code":-7399,"desc":"gacha_login_expired"}`), nil
		case auth == "Bearer empty-token":
			return silverReply(200, `{"code":0,"data":[]}`), nil
		case r.URL.Query().Get("page") == "1":
			return silverReply(200, `{"code":0,"data":{"total_page":2,"next_cursor":"next","log_data":[{"item_name":"Newest","pool_type_name":"Debut Performance","level":3,"date":"2026-12-19 10:00:00"}]}}`), nil
		case r.URL.Query().Get("page") == "2":
			return silverReply(200, `{"code":0,"data":{"page":2,"total_page":0,"list":[{"item_name":"Older","pool_type_name":"Debut Performance","level":0,"date":"2026-12-18 10:00:00"}]}}`), nil
		}
		return silverReply(400, ""), nil
	})
	mux := http.NewServeMux()
	mux.HandleFunc("POST "+silverDirectPath, s.guard(func(r *http.Request) (any, error) { return s.readSilver(r, silverHTTPClient(rt)) }))
	mux.Handle("/", h)
	srv := httptest.NewServer(mux)
	defer srv.Close()
	if out, err := exec.Command("node", "testdata/silver-browser.cjs", srv.URL).CombinedOutput(); err != nil {
		t.Fatalf("瀏覽器測試失敗 %s", out)
	}
}
