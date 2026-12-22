package main

// 共用 HTTP 元件：無代理 client、5 次指數退避重試、錯誤分類、token 遮蔽。
// 終末地與之後的 HoYo 同步都走這裡。

import (
	"bytes"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"
)

// ErrTooFrequent 表示請求過於頻繁（HTTP 429 或 API 的頻繁錯誤碼）；會重試，用完次數才回傳。
var ErrTooFrequent = errors.New("請求過於頻繁")

const (
	maxAttempts   = 5
	backoffBase   = 200 * time.Millisecond
	backoffMax    = 5 * time.Second
	clientTimeout = 20 * time.Second
)

// 憑證請求不可經系統代理：複製 DefaultTransport 後清掉 Proxy。
var httpClient = newHTTPClient()

func newHTTPClient() *http.Client {
	tr := http.DefaultTransport.(*http.Transport).Clone()
	tr.Proxy = nil
	return &http.Client{Timeout: clientTimeout, Transport: tr}
}

// sleepFn 可由測試替換，避免真的等待。
var sleepFn = time.Sleep

// backoffDelay 回傳第 attempt 次失敗（從 1 起算）後的等待時間：0.2s 起倍增，上限 5s。
func backoffDelay(attempt int) time.Duration {
	if attempt < 1 {
		attempt = 1
	}
	d := backoffBase
	for i := 1; i < attempt; i++ {
		d *= 2
		if d >= backoffMax {
			return backoffMax
		}
	}
	if d > backoffMax {
		d = backoffMax
	}
	return d
}

// respClassifier 由呼叫端依回應判斷結果：
// nil 代表成功；ErrTokenExpired 不重試；ErrTooFrequent 與其他錯誤會重試。
// 回傳 permanentErr 包起來的錯誤也不重試。
type respClassifier func(status int, body []byte) error

type permanentErr struct{ err error }

func (p permanentErr) Error() string { return p.err.Error() }
func (p permanentErr) Unwrap() error { return p.err }

// permanent 標記不應重試的錯誤。
func permanent(err error) error { return permanentErr{err} }

func isPermanent(err error) bool {
	var p permanentErr
	return errors.Is(err, ErrTokenExpired) || errors.As(err, &p)
}

// withRetry 最多執行 fn maxAttempts 次；過期與 permanent 錯誤立即回傳。
func withRetry(fn func() error) error {
	var last error
	for attempt := 1; attempt <= maxAttempts; attempt++ {
		last = fn()
		if last == nil || isPermanent(last) {
			return last
		}
		if attempt < maxAttempts {
			sleepFn(backoffDelay(attempt))
		}
	}
	return last
}

// redact 把訊息中的機敏字串（原始與 URL 編碼形式）換成 ***。
func redact(s string, secrets ...string) string {
	for _, sec := range secrets {
		if sec == "" {
			continue
		}
		s = strings.ReplaceAll(s, sec, "***")
		s = strings.ReplaceAll(s, url.QueryEscape(sec), "***")
		s = strings.ReplaceAll(s, url.PathEscape(sec), "***")
	}
	return s
}

// cleanErr 去掉 *url.Error 內含的完整 URL，只留主機與底層原因。
func cleanErr(err error, secrets ...string) error {
	var ue *url.Error
	if errors.As(err, &ue) {
		host := ""
		if p, perr := url.Parse(ue.URL); perr == nil {
			host = p.Host
		}
		return errors.New(redact(fmt.Sprintf("請求 %s 失敗：%v", host, ue.Err), secrets...))
	}
	return errors.New(redact(err.Error(), secrets...))
}

// doRequest 送出請求並依 classify 判斷；網路錯誤、5xx、429 與其他錯誤會依退避重試。
// classify 為 nil 時只依 HTTP 狀態判斷。secrets 會從任何回傳的錯誤訊息中遮蔽。
// 成功時回傳 HTTP 狀態與回應本文。
func doRequest(method, u string, body []byte, headers map[string]string,
	classify respClassifier, secrets ...string) (int, []byte, error) {

	var status int
	var out []byte
	err := withRetry(func() error {
		var rd io.Reader
		if body != nil {
			rd = bytes.NewReader(body)
		}
		req, err := http.NewRequest(method, u, rd)
		if err != nil {
			return permanent(cleanErr(err, secrets...))
		}
		for k, v := range headers {
			req.Header.Set(k, v)
		}
		resp, err := httpClient.Do(req)
		if err != nil {
			return cleanErr(err, secrets...)
		}
		defer resp.Body.Close()
		b, err := io.ReadAll(resp.Body)
		if err != nil {
			return cleanErr(err, secrets...)
		}
		status, out = resp.StatusCode, b
		if resp.StatusCode == http.StatusTooManyRequests {
			return ErrTooFrequent
		}
		if classify != nil {
			if cerr := classify(resp.StatusCode, b); cerr != nil {
				return maskErr(cerr, secrets...)
			}
			return nil
		}
		if resp.StatusCode >= 500 {
			return fmt.Errorf("HTTP %d", resp.StatusCode)
		}
		return nil
	})
	return status, out, err
}

// maskedErr 保留錯誤鏈（errors.Is 可用），但訊息已遮蔽機敏字串。
type maskedErr struct {
	err error
	msg string
}

func (m maskedErr) Error() string { return m.msg }
func (m maskedErr) Unwrap() error { return m.err }

func maskErr(err error, secrets ...string) error {
	return maskedErr{err: err, msg: redact(err.Error(), secrets...)}
}
