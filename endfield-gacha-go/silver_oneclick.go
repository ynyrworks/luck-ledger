package main

import (
	"bytes"
	"context"
	"errors"
	"log"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"time"
)

// 白銀之城「一鍵本機取得」：呼叫同資料夾的 silver-oneclick 子程序在本機取得完整入口字串，
// 子程序以單行 stdout 交回字串（用後立即清零），再交給既有直讀逐頁讀取並寫本地。
// 整合方式刻意選「Rust 只產生字串、Go 沿用現有直讀」：現有直讀已處理翻頁、限流 429 退避、
// 去重、寫庫與統計，不在兩種語言各做一遍；Rust 只做 Go 做不到的本機登入握手與逐池換 token。

// silverOneClickExeName 是本機取得模組的檔名（與主程式同資料夾）。
var silverOneClickExeName = exeName("silver-oneclick")

// runSilverOneClick 執行本機取得子程序；可於測試替換，避免相依真實 Rust 執行檔。
// 回傳 stdout（可能含敏感字串，呼叫端須清零）、已遮蔽的 stderr，以及執行錯誤。
var runSilverOneClick = func(ctx context.Context, exePath string, args ...string) (stdout []byte, stderr string, err error) {
	cmd := exec.CommandContext(ctx, exePath, args...)
	var out, errb bytes.Buffer
	cmd.Stdout = &out
	cmd.Stderr = &errb
	err = cmd.Run()
	s := strings.TrimSpace(errb.String())
	if len(s) > 8<<10 {
		s = s[:8<<10]
	}
	return out.Bytes(), s, err
}

func exeName(base string) string {
	// 本工具以 Windows 為主；保留跨平台檔名組法。
	if runtime.GOOS == "windows" {
		return base + ".exe"
	}
	return base
}

func (s *server) silverOneClick(r *http.Request) (any, error) {
	return s.readSilverOneClick(r, silverHTTPClient(nil))
}

func (s *server) readSilverOneClick(r *http.Request, client *http.Client) (any, error) {
	exePath := filepath.Join(s.baseDir, silverOneClickExeName)
	if _, err := os.Stat(exePath); err != nil {
		client.CloseIdleConnections()
		log.Print("白銀一鍵 找不到本機取得模組，未連線")
		return nil, errors.New("找不到本機取得模組 " + silverOneClickExeName +
			"，請確認它與主程式放在同一資料夾；或改用下方手動貼上完整字串。")
	}

	// 子程序只做本機取得與官方認證換 token，給較短時限；讀庫/翻頁仍在 readSilverInput。
	ctx, cancel := context.WithTimeout(r.Context(), 3*time.Minute)
	defer cancel()

	stdout, stderr, err := runSilverOneClick(ctx, exePath)
	defer clear(stdout) // stdout 可能含完整字串，用後清零
	if err != nil {
		client.CloseIdleConnections()
		msg := stderr // 子程序的 stderr 已遮蔽，可原樣呈現以利主人定位
		if msg == "" {
			if ctx.Err() != nil {
				msg = "本機取得逾時或已取消，未寫入"
			} else {
				msg = "本機取得模組執行失敗，未寫入"
			}
		}
		log.Print("白銀一鍵 取得失敗（診斷已遮蔽），未寫入")
		return nil, errors.New(msg)
	}

	// 只取第一行（去尾端換行），其餘忽略。
	line := stdout
	if i := bytes.IndexByte(line, '\n'); i >= 0 {
		line = line[:i]
	}
	line = bytes.TrimRight(line, "\r")
	if len(line) == 0 {
		client.CloseIdleConnections()
		log.Print("白銀一鍵 未產生有效字串，未寫入")
		return nil, errors.New("本機取得未產生有效字串，未寫入。請改用手動貼上完整字串。")
	}

	// 複製一份交給既有直讀（readSilverInput 會清零 input），原 stdout 由本函式 defer 清零。
	input := append([]byte(nil), line...)
	return s.readSilverInput(r.Context(), client, input, r.URL.Query().Get("pool"))
}
