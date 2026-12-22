package main

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// stubOneClick 以合成輸出替換本機取得子程序，並在 baseDir 放一個假的 exe 讓 os.Stat 通過。
func stubOneClick(t *testing.T, s *server, stdout, stderr string, runErr error) {
	t.Helper()
	if err := os.WriteFile(filepath.Join(s.baseDir, silverOneClickExeName), []byte("stub"), 0o755); err != nil {
		t.Fatal(err)
	}
	old := runSilverOneClick
	runSilverOneClick = func(ctx context.Context, exePath string, args ...string) ([]byte, string, error) {
		return []byte(stdout), stderr, runErr
	}
	t.Cleanup(func() { runSilverOneClick = old })
}

func TestSilverOneClickMissingModule(t *testing.T) {
	stubSilverSleep(t)
	s, _ := testServer(t)
	// 刻意不放 exe；確保 baseDir 沒有該檔。
	_ = os.Remove(filepath.Join(s.baseDir, silverOneClickExeName))
	r := httptest.NewRequest("POST", "/api/silverpalace/oneclick", nil)
	_, err := s.silverOneClick(r)
	if err == nil || !strings.Contains(err.Error(), "找不到本機取得模組") {
		t.Fatalf("缺少模組應給出明確提示：%v", err)
	}
	if n := count(t, s.store.db, "accounts"); n != 0 {
		t.Fatal("不應建立帳號")
	}
}

func TestSilverOneClickSubprocessErrorSurfacesMaskedStderr(t *testing.T) {
	stubSilverSleep(t)
	s, _ := testServer(t)
	stubOneClick(t, s, "", "[官方登入握手] 規格待補，未送出任何請求。", errors.New("exit status 3"))
	client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
		t.Fatal("子程序失敗時不應連線官方")
		return nil, nil
	}))
	r := httptest.NewRequest("POST", "/api/silverpalace/oneclick", nil)
	_, err := s.readSilverOneClick(r, client)
	if err == nil || !strings.Contains(err.Error(), "規格待補") {
		t.Fatalf("應原樣呈現子程序遮蔽後的 stderr：%v", err)
	}
	if n := count(t, s.store.db, "accounts"); n != 0 {
		t.Fatal("失敗時不應建立帳號")
	}
}

func TestSilverOneClickEmptyOutput(t *testing.T) {
	stubSilverSleep(t)
	s, _ := testServer(t)
	stubOneClick(t, s, "\n", "", nil)
	client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
		t.Fatal("無有效字串時不應連線官方")
		return nil, nil
	}))
	r := httptest.NewRequest("POST", "/api/silverpalace/oneclick", nil)
	_, err := s.readSilverOneClick(r, client)
	if err == nil || !strings.Contains(err.Error(), "未產生有效字串") {
		t.Fatalf("空輸出應明確回報：%v", err)
	}
}

func TestSilverOneClickSuccessFeedsDirectRead(t *testing.T) {
	stubSilverSleep(t)
	s, _ := testServer(t)
	tok := silverFakeValue()
	// Rust 子程序以單行（含結尾換行）交回完整字串。
	stubOneClick(t, s, "321|976|2001:"+tok+"\n", "本機來源：…", nil)

	calls := 0
	client := silverHTTPClient(silverFixture(func(r *http.Request) (*http.Response, error) {
		calls++
		if r.URL.Host != "pd-release-asia-gacha.silverpalacegame.com" || r.Header.Get("Authorization") != "Bearer "+tok {
			t.Fatalf("查詢邊界或授權不符：host=%s", r.URL.Host)
		}
		if strings.Contains(r.URL.RawQuery, tok) {
			t.Fatal("授權不應出現在查詢字串")
		}
		return silverReply(200, `{"code":0,"data":{"total_page":"1","log_data":[`+
			`{"item_name":"X","level":1,"date":"2026-12-18 10:00:00","pool_type_name":"Limited-Time Repertoire"}]}}`), nil
	}))
	r := httptest.NewRequest("POST", "/api/silverpalace/oneclick?pool=limited", strings.NewReader(""))
	result, err := s.readSilverOneClick(r, client)
	if err != nil {
		t.Fatal(err)
	}
	data, _ := json.Marshal(result)
	if strings.Contains(string(data), tok) {
		t.Fatal("結果不應回傳授權")
	}
	var res struct {
		UID string `json:"uid"`
	}
	if json.Unmarshal(data, &res) != nil || res.UID != "SP-976-321" {
		t.Fatalf("帳號 UID 不符：%s", res.UID)
	}
	if calls != 1 {
		t.Fatalf("應剛好讀一頁，實際 %d", calls)
	}
	accounts, err := s.store.accounts()
	if err != nil || len(accounts) != 1 || accounts[0].UID != "SP-976-321" || accounts[0].HasToken {
		t.Fatal("帳號不符或不應保存 token")
	}
}
