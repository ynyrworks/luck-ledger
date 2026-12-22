package main

import (
	"encoding/csv"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"regexp"
	"strconv"
	"strings"
	"time"
)

var silverUID = regexp.MustCompile("^[A-Za-z0-9_-]{1,40}$")

func (s *server) importSilver(r *http.Request) (any, error) {
	var in struct {
		UID, Pool, Text string
		Pages           []silverPage
	}
	r.Body = http.MaxBytesReader(nil, r.Body, 4<<20)
	if err := decode(r, &in); err != nil {
		return nil, err
	}
	uid := strings.TrimSpace(in.UID)
	if !silverUID.MatchString(uid) {
		return nil, errors.New("請輸入 UID 或本機代號（1 至 40 個英數字、底線或連字號）")
	}
	data := strings.TrimSpace(strings.TrimPrefix(in.Text, "\uFEFF"))
	var rows []importRow
	var err error
	source := "silver-manual"
	if in.Pages != nil {
		if data != "" {
			return nil, errors.New("請分開匯入官方分頁與其他紀錄")
		}
		source = "silver-pages"
		rows, err = silverPages(in.Pool, in.Pages)
	} else if strings.HasPrefix(data, "{") {
		source = "silver-palace-pity"
		rows, err = silverBackup(data)
	} else {
		rows, err = silverCSV(in.Pool, data)
	}
	if err != nil {
		return nil, err
	}
	if len(rows) == 0 {
		return nil, errors.New("沒有抽卡紀錄")
	}
	for i := range rows {
		rows[i].Game = gameSilver
		rows[i].UID = uid
		rows[i].Count = 1
	}
	res := newImportResult()
	if err = s.store.importRows(rows, source, res); err != nil {
		return nil, err
	}
	res.Skipped[gameSilver] = len(rows) - res.Added[gameSilver]
	return res, nil
}

func validSilverName(name string) bool {
	// 名稱也會匯出至試算表，排除公式、網址及控制字元。
	return len(name) <= 240 && !strings.ContainsAny(name, "\r\n\t\x00=") &&
		!strings.Contains(name, "://") && (name == "" || !strings.ContainsRune("+-@", rune(name[0])))
}

// 序號依各類卡池從舊到新編號，同秒同名也能保留。
func silverCSV(pool, data string) ([]importRow, error) {
	if _, ok := gameOf(gameSilver).category(pool); !ok {
		return nil, errors.New("請選擇卡池")
	}
	rd := csv.NewReader(strings.NewReader(data))
	rd.FieldsPerRecord = -1
	var rows []importRow
	for i := 1; ; i++ {
		cols, err := rd.Read()
		if err == io.EOF {
			break
		}
		if err != nil || len(cols) < 3 || len(cols) > 4 {
			return nil, fmt.Errorf("第 %d 筆請填序號,星級,名稱，可再加時間", i)
		}
		for j := range cols {
			cols[j] = strings.TrimSpace(cols[j])
		}
		id, e := strconv.ParseUint(cols[0], 10, 64)
		rank := cols[1]
		itemType := ""
		if gameOf(gameSilver).FeaturedLimits[pool] > 0 {
			switch strings.ToUpper(rank) {
			case "5UP":
				rank, itemType = "5", "f"
			case "5歪":
				rank, itemType = "5", "o"
			}
		}
		if e != nil || id == 0 || (rank != "3" && rank != "4" && rank != "5") || cols[2] == "" || !validSilverName(cols[2]) {
			return nil, fmt.Errorf("第 %d 筆請核對正整數序號、星級（3、4、5）及名稱", i)
		}
		row := importRow{NativeType: pool, RecordID: strconv.FormatUint(id, 10), Rank: int(rank[0] - '0'), Name: cols[2], ItemType: itemType}
		if len(cols) == 4 && cols[3] != "" {
			t, e := time.ParseInLocation(time.DateTime, cols[3], time.Local)
			if e != nil {
				return nil, fmt.Errorf("第 %d 筆時間格式應為 YYYY-MM-DD HH:MM:SS", i)
			}
			row.TimeMs = t.UnixMilli()
			row.TimeRaw = strconv.FormatInt(row.TimeMs, 10)
		}
		rows = append(rows, row)
	}
	return rows, nil
}

// https://silverpalacepity.com/assets/tracker.js 的 Export 直接輸出 data。
// t 是按鈕操作時間，不能當抽卡時間。n 未細分星級，tier 0 只計入總數與間隔。
func silverBackup(data string) ([]importRow, error) {
	var pools map[string][]struct {
		K, Item string
		C       int
		T       int64
	}
	if err := json.Unmarshal([]byte(data), &pools); err != nil {
		return nil, errors.New("無法解析 Silver Palace Pity 備份")
	}
	var rows []importRow
	for pool, events := range pools {
		cat, ok := gameOf(gameSilver).category(pool)
		if !ok {
			return nil, errors.New("備份含未知卡池")
		}
		seq := 0
		for i, event := range events {
			rank, name := 5, strings.TrimSpace(event.Item)
			if event.K == "n" && (event.C == 1 || event.C == 10) {
				rank, name = 0, "未記名"
			} else if (event.K == "f" || event.K == "o") && event.C == 1 && validSilverName(name) {
				if name == "" {
					name = "未記名"
				}
			} else {
				return nil, fmt.Errorf("%s 第 %d 筆備份格式錯誤", cat.Name, i+1)
			}
			if len(rows)+event.C > 100000 {
				return nil, errors.New("備份超過十萬抽")
			}
			for j := 0; j < event.C; j++ {
				seq++
				rows = append(rows, importRow{NativeType: pool, RecordID: strconv.Itoa(seq), Name: name, Rank: rank, ItemType: event.K})
			}
		}
	}
	return rows, nil
}
