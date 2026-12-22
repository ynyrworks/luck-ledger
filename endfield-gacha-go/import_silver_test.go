package main

import (
	"encoding/json"
	"testing"
)

func TestSilverImport(t *testing.T) {
	s, h := testServer(t)
	submit := func(uid, pool, data string, want int) {
		t.Helper()
		body, _ := json.Marshal(map[string]string{"uid": uid, "pool": pool, "text": data})
		w := post(h, "/api/import/silverpalace", string(body))
		if want < 0 {
			if w.Code != 400 {
				t.Fatalf("應拒絕匯入，收到 %d %s", w.Code, w.Body)
			}
			return
		}
		var res ImportResult
		if w.Code != 200 || json.Unmarshal(w.Body.Bytes(), &res) != nil || res.Added[gameSilver] != want {
			t.Fatalf("預期新增 %d 筆，收到 %d %s", want, w.Code, w.Body)
		}
	}
	const data = "10,4,甲,2026-12-14 18:00:00\n1,3,乙\n2,5,灰姑娘"
	submit("A", "limited", data, 3)
	submit("A", "limited", data, 0)
	submit("A", "limited", "11,4,甲\n02,5,丙", -1)
	submit("A", "motive", "1,5,卡", 1)
	submit("B", "limited", "1,5,另一帳號", 1)
	for _, bad := range []string{"", "1,6,甲", "1,3,乙,昨天", "1,5,=1", "1,3,甲\n2,4", "{\"bad\":[]}", "{\"limited\":[{\"k\":\"n\",\"c\":-1}]}"} {
		submit("C", "limited", bad, -1)
	}
	submit("", "limited", data, -1)
	submit("C", "bad", data, -1)
	acc, err := s.store.accounts()
	if err != nil || len(acc) != 2 {
		t.Fatalf("帳號數 %d %v", len(acc), err)
	}
	for _, a := range acc {
		if a.UID != "A" {
			continue
		}
		rows, err := s.store.pulls(a.ID, "")
		if err != nil || len(rows) != 4 || rows[2].TimeMs == 0 || rows[2].PoolName != "限時劇目" {
			t.Fatalf("紀錄 %+v %v", rows, err)
		}
		st := computeStats(rows)
		if len(st) != 2 || st[0].Total != 3 || st[0].PityMax != 0 || st[0].Pity != 1 || st[0].SixList[0].Pity != 2 || st[1].Kind != "weapon" {
			t.Fatalf("統計 %+v", st)
		}
	}
}

func TestSilverPityBackup(t *testing.T) {
	s, h := testServer(t)
	const data = `{"limited":[{"k":"n","c":10,"item":"","t":100},{"k":"o","c":1,"item":"甲","t":200},{"k":"n","c":1,"item":"","t":300}],"debut":[{"k":"f","c":1,"item":"","t":400}]}`
	body, _ := json.Marshal(map[string]string{"uid": "test", "text": data})
	for _, skipped := range []int{0, 13} {
		w := post(h, "/api/import/silverpalace", string(body))
		var res ImportResult
		if w.Code != 200 || json.Unmarshal(w.Body.Bytes(), &res) != nil || res.Skipped[gameSilver] != skipped {
			t.Fatal(w.Body)
		}
	}
	acc, err := s.store.accounts()
	if err != nil || len(acc) != 1 {
		t.Fatal(err)
	}
	rows, err := s.store.pulls(acc[0].ID, "")
	if err != nil || len(rows) != 13 {
		t.Fatal(err)
	}
	st := computeStats(rows)
	if len(st) != 2 || st[0].Six != 1 || st[0].Five+st[0].Four != 0 || st[0].Pity != 1 || st[0].SixList[0].Pity != 11 || st[0].SixList[0].GachaTs != "" || st[1].Six != 1 {
		t.Fatalf("備份統計 %+v", st)
	}
}

func TestSilverFeaturedCounter(t *testing.T) {
	s, h := testServer(t)
	const path = "/api/import/silverpalace"
	for _, body := range []string{
		`{"uid":"A","pool":"limited","text":"1,5UP,甲\n2,4,乙\n3,5歪,丙\n4,3,丁"}`,
		`{"uid":"A","pool":"motive","text":"1,5UP,卡"}`,
	} {
		if w := post(h, path, body); w.Code != 200 {
			t.Fatal(w.Body)
		}
	}
	accounts, err := s.store.accounts()
	if err != nil || len(accounts) != 1 {
		t.Fatal(err)
	}
	stats := func() []PoolStats {
		rows, err := s.store.pulls(accounts[0].ID, "")
		if err != nil {
			t.Fatal(err)
		}
		return computeStats(rows)
	}
	st := stats()
	if len(st) != 2 || st[0].FeaturedLimit != 100 || st[0].SinceFeatured == nil || *st[0].SinceFeatured != 3 || st[0].Pity != 1 || st[1].FeaturedLimit != 80 || st[1].SinceFeatured == nil || *st[1].SinceFeatured != 0 {
		t.Fatalf("限定計數 %+v", st)
	}
	if w := post(h, path, `{"uid":"A","pool":"limited","text":"5,5,未確認"}`); w.Code != 200 {
		t.Fatal(w.Body)
	}
	if stats()[0].SinceFeatured != nil {
		t.Fatal("未知五星應中斷限定計數")
	}
}
