package main

import (
	"encoding/binary"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// 合成最小 blockfile 快取：index + data_1（entry，256 位元組區塊）+ data_2（長 key，256 位元組區塊）。
type fakeEntry struct {
	key      string
	creation uint64 // Chromium 微秒
	next     int    // 同桶下一個 entry 的索引，-1 為無
}

// block256Addr 組出 256 位元組區塊檔的位址。
func block256Addr(file, start, nblocks int) uint32 {
	return 0x80000000 | 2<<28 | uint32(nblocks-1)<<24 | uint32(file)<<16 | uint32(start)
}

func makeBlockFile(thisFile int16, blocks int) []byte {
	b := make([]byte, blockHeaderSize+blocks*256)
	binary.LittleEndian.PutUint32(b[0:], blockMagic)
	binary.LittleEndian.PutUint32(b[4:], blockVersion20)
	binary.LittleEndian.PutUint16(b[8:], uint16(thisFile))
	return b
}

func chromiumTime(unix int64) uint64 { return uint64(unix+11_644_473_600) * 1_000_000 }

// buildFakeCache 寫出快取資料夾；heads 為索引表中放入的 entry 索引（桶頭）。
func buildFakeCache(t *testing.T, ents []fakeEntry, heads []int) string {
	t.Helper()
	dir := testDir(t)
	d1 := makeBlockFile(1, len(ents))
	d2 := makeBlockFile(2, 64*len(ents)+1)
	d2next := 0
	for i, e := range ents {
		off := blockHeaderSize + i*256
		blk := d1[off : off+256]
		next := uint32(0)
		if e.next >= 0 {
			next = block256Addr(1, e.next, 1)
		}
		binary.LittleEndian.PutUint32(blk[4:], next)
		binary.LittleEndian.PutUint64(blk[24:], e.creation)
		binary.LittleEndian.PutUint32(blk[32:], uint32(len(e.key)))
		if len(e.key) > entryBlockKeySize {
			// 長 key 放進 data_2：每個 key 最多占 4 個區塊（1024 位元組）
			n := (len(e.key) + 255) / 256
			if n > 4 {
				t.Fatal("測試 key 太長")
			}
			binary.LittleEndian.PutUint32(blk[36:], block256Addr(2, d2next, n))
			copy(d2[blockHeaderSize+d2next*256:], e.key)
			d2next += n
		} else {
			copy(blk[entryKeyOffset:], e.key)
		}
	}
	idx := make([]byte, indexHeaderSize+4*16)
	binary.LittleEndian.PutUint32(idx[0:], indexMagic)
	binary.LittleEndian.PutUint32(idx[4:], indexVersion21)
	binary.LittleEndian.PutUint32(idx[28:], 16)
	for i, h := range heads {
		binary.LittleEndian.PutUint32(idx[indexHeaderSize+4*i:], block256Addr(1, h, 1))
	}
	for name, b := range map[string][]byte{"index": idx, "data_1": d1, "data_2": d2} {
		if err := os.WriteFile(filepath.Join(dir, name), b, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	return dir
}

func TestDiskCacheListKeys(t *testing.T) {
	long := "1/0/https://example.invalid/" + strings.Repeat("a", 300)
	ts := int64(1_760_000_000)
	ents := []fakeEntry{
		{key: "short-key", creation: chromiumTime(ts), next: 1}, // 0 -> 1 鏈結
		{key: long, creation: chromiumTime(ts + 5), next: -1},
		{key: "other", creation: chromiumTime(ts + 9), next: -1},
	}
	dir := buildFakeCache(t, ents, []int{0, 2})
	ks, err := listCacheKeys(dir, false)
	if err != nil {
		t.Fatal(err)
	}
	if len(ks) != 3 {
		t.Fatalf("應有 3 個 key，得到 %d", len(ks))
	}
	got := map[string]cacheKey{}
	for _, k := range ks {
		got[k.Key] = k
	}
	if k, ok := got[long]; !ok || !k.LongKey || k.Timestamp != ts+5 {
		t.Fatalf("長 key 錯誤：%+v", k)
	}
	if k := got["short-key"]; k.LongKey || k.Timestamp != ts {
		t.Fatalf("短 key 錯誤：%+v", k)
	}
	lo, err := listCacheKeys(dir, true)
	if err != nil || len(lo) != 1 || lo[0].Key != long {
		t.Fatalf("longOnly 應只有長 key：%v %v", lo, err)
	}
}

func TestDiskCacheBadInputs(t *testing.T) {
	ents := []fakeEntry{{key: "a", creation: chromiumTime(1_760_000_000), next: -1}}
	dir := buildFakeCache(t, ents, []int{0})

	mutate := func(name string, f func(b []byte) []byte) string {
		d := testDir(t)
		for _, n := range []string{"index", "data_1", "data_2"} {
			b, _ := os.ReadFile(filepath.Join(dir, n))
			if n == name {
				b = f(b)
			}
			os.WriteFile(filepath.Join(d, n), b, 0o644)
		}
		return d
	}
	cases := map[string]string{
		"index 截斷":     mutate("index", func(b []byte) []byte { return b[:100] }),
		"index 表格截斷":   mutate("index", func(b []byte) []byte { return b[:indexHeaderSize+8] }),
		"index magic":  mutate("index", func(b []byte) []byte { b[0] ^= 0xFF; return b }),
		"data_1 magic": mutate("data_1", func(b []byte) []byte { b[1] ^= 0xFF; return b }),
		"data_1 截斷":    mutate("data_1", func(b []byte) []byte { return b[:blockHeaderSize+10] }),
		"data_2 magic": mutate("data_2", func(b []byte) []byte { b[2] ^= 0xFF; return b }),
		"data_2 缺檔":    mutate("data_2", func(b []byte) []byte { return nil }),
	}
	for name, d := range cases {
		if name == "data_2 缺檔" {
			os.Remove(filepath.Join(d, "data_2"))
		}
		if _, err := listCacheKeys(d, false); err == nil {
			t.Errorf("%s：應回傳錯誤", name)
		}
	}
	if _, err := listCacheKeys(filepath.Join(testDir(t), "none"), false); err == nil {
		t.Error("資料夾不存在應回傳錯誤")
	}
}

func TestDiskCacheCycleAndBadKeyLen(t *testing.T) {
	// 兩個 entry 互指
	dir := buildFakeCache(t, []fakeEntry{
		{key: "a", creation: chromiumTime(1_760_000_000), next: 1},
		{key: "b", creation: chromiumTime(1_760_000_000), next: 0},
	}, []int{0})
	done := make(chan error, 1)
	go func() { _, err := listCacheKeys(dir, false); done <- err }()
	if err := <-done; err == nil || !strings.Contains(err.Error(), "循環") {
		t.Fatalf("循環鏈結應回傳錯誤：%v", err)
	}
	// 自指
	dir = buildFakeCache(t, []fakeEntry{{key: "a", creation: 1, next: 0}}, []int{0})
	if _, err := listCacheKeys(dir, false); err == nil {
		t.Fatal("自指應回傳錯誤")
	}
	// key 長度不合理
	dir = buildFakeCache(t, []fakeEntry{{key: "a", creation: 1, next: -1}}, []int{0})
	p := filepath.Join(dir, "data_1")
	b, _ := os.ReadFile(p)
	binary.LittleEndian.PutUint32(b[blockHeaderSize+32:], 0xFFFFFFF0)
	os.WriteFile(p, b, 0o644)
	if _, err := listCacheKeys(dir, false); err == nil {
		t.Fatal("key 長度為負應回傳錯誤")
	}
	// 位址越界
	dir = buildFakeCache(t, []fakeEntry{{key: "a", creation: 1, next: -1}}, []int{0})
	p = filepath.Join(dir, "index")
	b, _ = os.ReadFile(p)
	binary.LittleEndian.PutUint32(b[indexHeaderSize:], block256Addr(1, 5000, 1))
	os.WriteFile(p, b, 0o644)
	if _, err := listCacheKeys(dir, false); err == nil {
		t.Fatal("位址越界應回傳錯誤")
	}
}
