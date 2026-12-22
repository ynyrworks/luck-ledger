package main

import (
	"encoding/json"
	"strings"
	"testing"
)

func TestSilverPagesAPI(t *testing.T) {
	s, h := testServer(t)
	const newest = `{"number":1,"code":0,"data":{"page":1,"total_page":2,"next_cursor":"not-stored","log_data":[
 {"item_name":"乙","level":1,"date":"2026-12-19 11:00:00","pool_type_name":"限時劇目"},
 {"item_name":"甲","level":"4","date":"2026-12-19 10:00:00","pool_type_name":"限時劇目"}]}}`
	const oldest = `{"number":2,"code":0,"data":{"total_page":"2","log_data":[
 {"item_name":"同名","level":0,"date":"2026/12/18 10:00:00","pool_type_name":"限时剧目"},
 {"item_name":"同名","level":0,"date":"2026/12/18 10:00:00","pool_type_name":"限时剧目"}]}}`
	submit := func(pages string, want int, fail string) {
		t.Helper()
		w := post(h, "/api/import/silverpalace", `{"uid":"test","pool":"limited","pages":[`+pages+`]}`)
		if fail != "" {
			if w.Code != 400 || !strings.Contains(w.Body.String(), fail) {
				t.Fatalf("預期拒絕 %q，收到 %d %s", fail, w.Code, w.Body)
			}
			return
		}
		var result ImportResult
		if w.Code != 200 || json.Unmarshal(w.Body.Bytes(), &result) != nil || result.Added[gameSilver] != want || result.Skipped[gameSilver] != 4-want {
			t.Fatalf("匯入錯誤 %d %s", w.Code, w.Body)
		}
	}
	submit(newest, 0, "缺少第 2 頁")
	submit(oldest, 0, "缺少第 1 頁")
	submit(newest+","+newest, 0, "重複")
	submit(strings.Replace(oldest, `"number":2`, `"number":1`, 1)+","+oldest, 0, "內容完全相同")
	for _, tc := range []struct{ from, to, msg string }{
		{`"code":0`, `"code":4`, "成功"},
		{`"page":1`, `"page":2`, "頁碼"},
		{`"total_page":2`, `"total_page":3`, "總頁數不一致"},
		{"限時劇目", "固定劇目", "卡池"},
		{`"level":1`, `"level":9`, "level"},
		{"2026-12-19 11", "2026-12-17 11", "時間順序"},
		{"2026-12-19 11", "未知", "日期"},
		{"乙", "=cmd", "名稱"},
	} {
		submit(strings.Replace(newest, tc.from, tc.to, 1)+","+oldest, 0, tc.msg)
	}
	if acc, err := s.store.accounts(); err != nil || len(acc) != 0 {
		t.Fatalf("不完整的資料不得建立帳號 %v", err)
	}
	submit(oldest+","+newest, 4, "")
	submit(newest+","+oldest, 0, "")
	submit(strings.Replace(newest, "甲", "衝突", 1)+","+oldest, 0, "衝突")
	acc, err := s.store.accounts()
	if err != nil || len(acc) != 1 {
		t.Fatal(err)
	}
	rows, err := s.store.pulls(acc[0].ID, "")
	if err != nil || len(rows) != 4 || rows[0].ItemName != "同名" || rows[1].ItemName != "同名" || rows[2].ItemName != "甲" || rows[3].ItemName != "乙" {
		t.Fatalf("順序 %+v %v", rows, err)
	}
	st := computeStats(rows)
	if len(st) != 1 || st[0].Pity != 1 || st[0].Six != 1 || st[0].Five != 1 || st[0].Four != 2 || st[0].SinceFeatured == nil || *st[0].SinceFeatured != 1 {
		t.Fatalf("統計 %+v", st)
	}
	var n int
	if err := s.store.db.QueryRow("SELECT COUNT(*) FROM records WHERE raw_json<>'' OR source<>'silver-pages'").Scan(&n); err != nil || n != 0 {
		t.Fatalf("不應寫入原始回應 %d %v", n, err)
	}
}

func TestSilverDateAndLevelTolerance(t *testing.T) {
	goodDates := []string{
		"\uFEFF2026-12-19 10:05:01",
		"2026/12/19 9:5:3",
		"2026.12.19 09:05",
		"2026/12/19 10:05:01 +08:00",
		"2026-12-19 10:05:01 (UTC+8)",
		"2026-12-19T10:05:01Z",
		"2026-12-19T10:05:01.123+08:00",
		"12/19/2026 02:30:00 PM",
		"19/12/2026 14:30:00",
		"Dec 19, 2026 10:05:01",
		"2026年12月19日 10時05分01秒",
		"20261219100501",
		"2026-12-19",
		"1766100000",
		"1766100000000",
		"1766100000.5",
	}
	for _, raw := range goodDates {
		if _, stamp, ok := parseSilverDate(raw); !ok || stamp == "" {
			t.Fatalf("應可解析日期 %q", raw)
		}
	}
	for _, bad := range []string{"", "?", "未知", "0", "1970-01-01 00:00:00"} {
		if _, _, ok := parseSilverDate(bad); ok {
			t.Fatalf("不應解析無效日期 %q", bad)
		}
	}

	levelCases := []struct {
		entry    silverLog
		wantRank int
		wantKind string
	}{
		{silverLog{Level: "0"}, 3, ""},
		{silverLog{Level: "0.0"}, 3, ""},
		{silverLog{Level: "normal"}, 3, ""},
		{silverLog{Level: "1"}, 4, ""},
		{silverLog{Level: "purple_up"}, 4, ""},
		{silverLog{Level: "3"}, 5, ""},
		{silverLog{Level: "yellow"}, 5, ""},
		{silverLog{Level: "4"}, 5, "f"},
		{silverLog{Level: "yellow-up"}, 5, "f"},
		{silverLog{Rarity: "5★", IsUp: "true"}, 5, "f"},
		{silverLog{Rarity: "4"}, 4, ""},
		{silverLog{Rarity: "3"}, 3, ""},
	}
	for _, tc := range levelCases {
		rank, kind, ok := parseSilverLevel("limited", tc.entry)
		if !ok || rank != tc.wantRank || kind != tc.wantKind {
			t.Fatalf("parseSilverLevel(%+v) = (%d,%q,%v), want (%d,%q,true)", tc.entry, rank, kind, ok, tc.wantRank, tc.wantKind)
		}
	}
}
