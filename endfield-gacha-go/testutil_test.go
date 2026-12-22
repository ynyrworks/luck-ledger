package main

import (
	"os"
	"testing"
	"time"
)

// testDir 取代 t.TempDir()：在 Windows 上，SQLite 關閉連線後，WAL/SHM 檔偶爾仍被
// 防毒或檔案索引短暫占用，RemoveAll 會回報 "directory is not empty"。
// 這裡在 t.Cleanup 中有上限（總計 5 秒）地重試刪除；仍失敗只記錄，不使測試失敗。
// 資料庫連線與背景工作必須由各測試自行先關閉（Cleanup 為後進先出，先註冊的後執行）。
func testDir(t testing.TB) string {
	t.Helper()
	dir, err := os.MkdirTemp("", "egtest-")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		deadline := time.Now().Add(5 * time.Second)
		for {
			err := os.RemoveAll(dir)
			if err == nil {
				return
			}
			if time.Now().After(deadline) {
				t.Logf("暫存資料夾清理失敗（已重試 5 秒）：%v", err)
				return
			}
			time.Sleep(50 * time.Millisecond)
		}
	})
	return dir
}
