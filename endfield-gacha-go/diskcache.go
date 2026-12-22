package main

// Chromium blockfile 磁碟快取讀取（只讀、只在記憶體處理，不複製或寫入任何檔案）。
//
// 移植自 HoYo.Gacha（https://github.com/lgou2w/HoYo.Gacha，提交 f4ba50817a098eec6295a0ed2c4006f9e4b6017f）
// 的 crates/diskcache/src/{addr,block_file,entry_store,index_file,key_collector}.rs，
// 原始碼採 MIT / Apache-2.0 授權，聲明見 third_party/hoyo-gacha/。
// 與原版的差異：所有讀取都做長度與邊界檢查；會沿 hash 鏈（next）走訪同一桶內的其他 entry，
// 並以已走訪集合偵測循環；壞資料一律回傳繁體中文錯誤，不會 panic 或無限迴圈。

import (
	"encoding/binary"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

const (
	indexMagic        = 0xC103CAC3
	indexVersion20    = 0x20000
	indexVersion21    = 0x20001
	indexHeaderSize   = 368 // 48 位元組標頭 + 208 pad + 112 lru
	blockMagic        = 0xC104CAC3
	blockVersion20    = 0x20000
	blockHeaderSize   = 8192
	entryStoreSize    = 256
	entryKeyOffset    = 96
	entryBlockKeySize = entryStoreSize - entryKeyOffset // 160

	// 單一快取檔的大小上限，避免誤指到巨大檔案時耗盡記憶體。
	maxCacheFileSize = 1 << 30
	// 索引表項目上限（Chromium 預設 0x10000，實際可更大）。
	maxIndexTable = 1 << 24
	// 單一 key 長度上限。
	maxKeyLen = 1 << 20
)

// cacheAddr 為 Chromium 快取位址（32 位元）。
type cacheAddr uint32

func (a cacheAddr) initialized() bool { return a&0x80000000 != 0 }
func (a cacheAddr) fileType() uint32  { return uint32(a&0x70000000) >> 28 }
func (a cacheAddr) isBlockFile() bool { return a&0x70000000 != 0 }
func (a cacheAddr) fileNumber() uint32 {
	if !a.isBlockFile() {
		return uint32(a & 0x0FFFFFFF)
	}
	return uint32(a&0x00FF0000) >> 16
}
func (a cacheAddr) startBlock() uint32 { return uint32(a & 0x0000FFFF) }
func (a cacheAddr) numBlocks() uint32  { return uint32(a&0x03000000)>>24 + 1 }
func (a cacheAddr) blockSize() uint32 {
	switch a.fileType() {
	case 1:
		return 36
	case 2:
		return 256
	case 3:
		return 1024
	case 4:
		return 4096
	case 5:
		return 8
	case 6:
		return 104
	case 7:
		return 48
	}
	return 0
}

// cacheBlockFile 為已讀入記憶體的 data_N 區塊檔。
type cacheBlockFile struct {
	thisFile int16
	data     []byte // 標頭之後的區塊資料
}

// cacheKey 為快取 entry 的 key 與建立時間。
type cacheKey struct {
	Key       string
	Timestamp int64 // Unix 秒；無法換算時為 0
	LongKey   bool
}

func readCacheFile(path string) ([]byte, error) {
	st, err := os.Stat(path)
	if err != nil {
		return nil, fmt.Errorf("找不到快取檔 %s：%v", filepath.Base(path), simplifyOSErr(err))
	}
	if st.IsDir() {
		return nil, fmt.Errorf("快取檔 %s 是資料夾", filepath.Base(path))
	}
	if st.Size() > maxCacheFileSize {
		return nil, fmt.Errorf("快取檔 %s 過大（%d 位元組），已略過", filepath.Base(path), st.Size())
	}
	b, err := os.ReadFile(path)
	if err != nil {
		return nil, fmt.Errorf("無法讀取快取檔 %s（遊戲可能正在使用，請關閉遊戲後重試）：%v", filepath.Base(path), simplifyOSErr(err))
	}
	return b, nil
}

// simplifyOSErr 只留底層原因，去掉冗長路徑。
func simplifyOSErr(err error) error {
	var pe *os.PathError
	if errors.As(err, &pe) {
		return pe.Err
	}
	return err
}

func le32(b []byte, off int) uint32 { return binary.LittleEndian.Uint32(b[off:]) }

// parseIndexTable 解析 index 檔，回傳已初始化的位址。
func parseIndexTable(b []byte) ([]cacheAddr, error) {
	if len(b) < indexHeaderSize {
		return nil, errors.New("index 檔過短，不是有效的快取索引")
	}
	if m := le32(b, 0); m != indexMagic {
		return nil, fmt.Errorf("index 檔的 magic 不符（0x%X），不是 Chromium 快取索引", m)
	}
	switch v := le32(b, 4); v {
	case indexVersion20, indexVersion21:
	default:
		return nil, fmt.Errorf("不支援的 index 版本 0x%X（只支援 2.x）", v)
	}
	tableLen := int32(le32(b, 28))
	if tableLen < 0 || tableLen > maxIndexTable {
		return nil, fmt.Errorf("index 檔的表格長度不合理（%d）", tableLen)
	}
	need := int64(indexHeaderSize) + 4*int64(tableLen)
	if int64(len(b)) < need {
		return nil, errors.New("index 檔被截斷，表格不完整")
	}
	var out []cacheAddr
	for i := 0; i < int(tableLen); i++ {
		a := cacheAddr(le32(b, indexHeaderSize+4*i))
		if a.initialized() {
			out = append(out, a)
		}
	}
	return out, nil
}

// parseBlockFile 解析 data_N 區塊檔標頭。
func parseBlockFile(b []byte, name string) (*cacheBlockFile, error) {
	if len(b) < blockHeaderSize {
		return nil, fmt.Errorf("%s 檔過短，不是有效的快取區塊檔", name)
	}
	if m := le32(b, 0); m != blockMagic {
		return nil, fmt.Errorf("%s 檔的 magic 不符（0x%X），不是 Chromium 快取區塊檔", name, m)
	}
	if v := le32(b, 4); v != blockVersion20 {
		return nil, fmt.Errorf("不支援的 %s 版本 0x%X（只支援 2.0）", name, v)
	}
	return &cacheBlockFile{
		thisFile: int16(binary.LittleEndian.Uint16(b[8:])),
		data:     b[blockHeaderSize:],
	}, nil
}

// readData 依位址取出區塊資料；位址不合法或越界回傳錯誤。
func (f *cacheBlockFile) readData(a cacheAddr) ([]byte, error) {
	if !a.initialized() {
		return nil, errors.New("快取位址未初始化")
	}
	if !a.isBlockFile() {
		return nil, errors.New("快取位址不是區塊檔")
	}
	if int64(a.fileNumber()) != int64(f.thisFile) {
		return nil, fmt.Errorf("快取位址的檔案編號（%d）與區塊檔（%d）不符", a.fileNumber(), f.thisFile)
	}
	bs := a.blockSize()
	if bs == 0 {
		return nil, errors.New("快取位址的區塊大小無效")
	}
	off := uint64(a.startBlock()) * uint64(bs)
	end := off + uint64(bs)*uint64(a.numBlocks())
	if end > uint64(len(f.data)) {
		return nil, errors.New("快取位址超出檔案範圍（檔案可能被截斷或已損毀）")
	}
	return f.data[off:end], nil
}

// listCacheKeys 列舉快取資料夾（含 index、data_1、data_2）內的 entry key。
// longOnly 為 true 時只回傳存在 data_2 的長 key（抽卡網址一定是長 key）。
func listCacheKeys(dir string, longOnly bool) ([]cacheKey, error) {
	idxBytes, err := readCacheFile(filepath.Join(dir, "index"))
	if err != nil {
		return nil, err
	}
	table, err := parseIndexTable(idxBytes)
	if err != nil {
		return nil, err
	}
	d1b, err := readCacheFile(filepath.Join(dir, "data_1"))
	if err != nil {
		return nil, err
	}
	d1, err := parseBlockFile(d1b, "data_1")
	if err != nil {
		return nil, err
	}
	d2b, err := readCacheFile(filepath.Join(dir, "data_2"))
	if err != nil {
		return nil, err
	}
	d2, err := parseBlockFile(d2b, "data_2")
	if err != nil {
		return nil, err
	}
	return collectKeys(table, d1, d2, longOnly)
}

// collectKeys 走訪索引表的每個桶；同一桶內以 next 串接，已走訪過的位址再出現即視為循環。
func collectKeys(table []cacheAddr, d1, d2 *cacheBlockFile, longOnly bool) ([]cacheKey, error) {
	var out []cacheKey
	visited := map[cacheAddr]bool{}
	for _, head := range table {
		for addr := head; addr.initialized(); {
			if visited[addr] {
				return nil, errors.New("快取索引的鏈結出現循環，檔案已損毀")
			}
			visited[addr] = true
			ent, err := d1.readData(addr)
			if err != nil {
				return nil, fmt.Errorf("讀取快取 entry 失敗：%w", err)
			}
			if len(ent) < entryStoreSize {
				return nil, errors.New("快取 entry 長度不足，檔案已損毀")
			}
			next := cacheAddr(le32(ent, 4))
			creation := binary.LittleEndian.Uint64(ent[24:])
			keyLen := int32(le32(ent, 32))
			longAddr := cacheAddr(le32(ent, 36))
			if keyLen < 0 || keyLen > maxKeyLen {
				return nil, fmt.Errorf("快取 entry 的 key 長度不合理（%d）", keyLen)
			}

			var key string
			isLong := longAddr.initialized()
			switch {
			case isLong:
				// 長 key 存放於 data_2；指到其他檔（如 data_3）的略過
				if longAddr.isBlockFile() && int64(longAddr.fileNumber()) == int64(d2.thisFile) {
					kd, err := d2.readData(longAddr)
					if err != nil {
						return nil, fmt.Errorf("讀取長 key 失敗：%w", err)
					}
					if int(keyLen) > len(kd) {
						return nil, errors.New("長 key 長度超過所在區塊，檔案已損毀")
					}
					key = string(kd[:keyLen])
				} else {
					addr = next
					continue
				}
			case !longOnly:
				n := int(keyLen)
				if n > entryBlockKeySize {
					n = entryBlockKeySize
				}
				key = string(ent[entryKeyOffset : entryKeyOffset+n])
			default:
				addr = next
				continue
			}
			out = append(out, cacheKey{Key: strings.ToValidUTF8(key, "�"), Timestamp: chromiumToUnix(creation), LongKey: isLong})
			addr = next
		}
	}
	return out, nil
}

// chromiumToUnix 把 Chromium 時間（1601-01-01 起算的微秒）換成 Unix 秒；超出範圍回傳 0。
func chromiumToUnix(us uint64) int64 {
	sec := us / 1_000_000
	const epochDiff = 11_644_473_600
	if sec < epochDiff || sec > epochDiff+1<<40 {
		return 0
	}
	return int64(sec - epochDiff)
}
