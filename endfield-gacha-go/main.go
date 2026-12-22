// 明日方舟：終末地 抽卡統計（Go 版）
//
// 執行後在本機 127.0.0.1 開一個網頁介面並自動開啟瀏覽器；
// 資料存在 exe 旁的 data/endfield_gacha_go.db，不會上傳到任何第三方。
package main

import (
	"crypto/rand"
	"encoding/hex"
	"flag"
	"fmt"
	"log"
	"net"
	"net/http"
	"os"
	"path/filepath"
)

func main() {
	port := flag.Int("port", 17788, "本機網頁介面的埠號（被占用時自動改用隨機埠）")
	noBrowser := flag.Bool("no-browser", false, "不要自動開啟瀏覽器")
	flag.Parse()

	exe, err := os.Executable()
	if err != nil {
		log.Fatal(err)
	}
	baseDir := filepath.Dir(exe)

	store, err := openStore(filepath.Join(baseDir, "data", "endfield_gacha_go.db"))
	if err != nil {
		fatal("無法開啟資料庫：%v", err)
	}

	b := make([]byte, 16)
	rand.Read(b)
	srv := &server{store: store, sync: &syncer{store: store}, secret: hex.EncodeToString(b), baseDir: baseDir}

	ln, err := net.Listen("tcp", fmt.Sprintf("127.0.0.1:%d", *port))
	if err != nil {
		ln, err = net.Listen("tcp", "127.0.0.1:0")
		if err != nil {
			fatal("無法開啟本機埠：%v", err)
		}
	}
	addr := "http://" + ln.Addr().String() + "/"

	fmt.Println("════════════════════════════════════════════")
	fmt.Println(" 終末地抽卡統計 已啟動")
	fmt.Println(" 介面網址：" + addr)
	fmt.Println(" 資料位置：" + filepath.Join(baseDir, "data"))
	fmt.Println(" 關閉這個視窗即結束程式")
	fmt.Println("════════════════════════════════════════════")

	if !*noBrowser {
		_ = openBrowser(addr)
	}
	if err := http.Serve(ln, srv.routes()); err != nil {
		fatal("伺服器錯誤：%v", err)
	}
}

func fatal(format string, a ...any) {
	fmt.Fprintf(os.Stderr, format+"\n", a...)
	fmt.Println("按 Enter 結束…")
	fmt.Scanln()
	os.Exit(1)
}
