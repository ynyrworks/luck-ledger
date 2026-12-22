package main

// HoYo.Gacha 資料庫匯入：永遠先複製到暫存資料夾再讀複本，原檔不會被修改。

import (
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"
)

// ImportResult 為匯入結果：Added 以遊戲為鍵、Skipped 以略過原因（業務編號或 UIGF 區塊）為鍵。
type ImportResult struct {
	Added   map[string]int `json:"added"`
	Skipped map[string]int `json:"skipped"`
}

func newImportResult() *ImportResult {
	return &ImportResult{Added: map[string]int{}, Skipped: map[string]int{}}
}

// importRow 為匯入前的通用列（尚未查登記表）。
type importRow struct {
	Game, UID  string
	NativeType string
	PoolID     string
	RecordID   string
	ItemID     string
	Name       string
	ItemType   string
	Lang       string
	TimeRaw    string
	TimeMs     int64
	Rank       int
	Count      int
	Raw        string
}

// importRows 在單一交易內為每個 (game, uid) 建立帳號並以 INSERT OR IGNORE 寫入；失敗全部不寫。
func (s *Store) importRows(rows []importRow, source string, res *ImportResult) error {
	tx, err := s.db.Begin()
	if err != nil {
		return err
	}
	defer tx.Rollback()
	accIDs := map[string]int64{}
	st, err := tx.Prepare(`INSERT OR IGNORE INTO records
		(account_id, category, native_type, pool_id, record_id, item_id, item_name, item_type,
		 rank_raw, tier, count, time_ms, time_raw, lang, source, raw_json)
		VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`)
	if err != nil {
		return err
	}
	defer st.Close()
	added := map[string]int{}
	for _, r := range rows {
		key := r.Game + "\x00" + r.UID
		id, ok := accIDs[key]
		if !ok {
			err := tx.QueryRow(`SELECT id FROM accounts WHERE game=? AND uid=? AND role_id=? AND server=''`,
				r.Game, r.UID, r.UID).Scan(&id)
			if errors.Is(err, sql.ErrNoRows) {
				ins, err := tx.Exec(`INSERT INTO accounts(game, server, uid, role_id, created_at) VALUES(?,?,?,?,?)`,
					r.Game, "", r.UID, r.UID, now())
				if err != nil {
					return err
				}
				if id, err = ins.LastInsertId(); err != nil {
					return err
				}
			} else if err != nil {
				return err
			}
			accIDs[key] = id
		}
		g := gameOf(r.Game)
		cat := r.NativeType
		if c, ok := g.category(r.NativeType); ok {
			cat = c.Category
		}
		out, err := st.Exec(id, cat, r.NativeType, r.PoolID, r.RecordID, r.ItemID, r.Name, r.ItemType,
			r.Rank, g.tierOfRank(r.Rank), r.Count, r.TimeMs, r.TimeRaw, r.Lang, source, r.Raw)
		if err != nil {
			return err
		}
		if c, _ := out.RowsAffected(); c > 0 {
			added[r.Game]++
		} else if r.Game == gameSilver {
			// 手填序號或社群備份的陣列位置可能重用，避免靜默合併不同結果。
			var same bool
			err := tx.QueryRow(`SELECT item_name=? AND rank_raw=? AND time_raw=? AND item_type=?
				FROM records WHERE account_id=? AND native_type=? AND record_id=?`,
				r.Name, r.Rank, r.TimeRaw, r.ItemType, id, r.NativeType, r.RecordID).Scan(&same)
			if err != nil {
				return err
			}
			if !same {
				return fmt.Errorf("%s 第 %s 抽與已有紀錄衝突，本次未寫入，請核對帳號與序號", poolTypeName(r.Game, r.NativeType), r.RecordID)
			}
		}
	}
	if err := tx.Commit(); err != nil {
		return err
	}
	for g, n := range added {
		res.Added[g] += n
	}
	return nil
}

func copyPlain(src, dst string) error {
	in, err := os.Open(src)
	if err != nil {
		return err
	}
	defer in.Close()
	out, err := os.Create(dst)
	if err != nil {
		return err
	}
	if _, err := io.Copy(out, in); err != nil {
		out.Close()
		return err
	}
	return out.Close()
}

// defaultHoyoPath 為 HoYo.Gacha 資料庫的預設位置。
func defaultHoyoPath() string {
	return filepath.Join(os.Getenv("USERPROFILE"), "Downloads", "HoYo.Gacha.v1.db")
}

// hoyoBusiness 把 HG_GACHA_RECORDS.business 對應到遊戲；其他值不匯入。
func hoyoBusiness(b int) (string, bool) {
	switch b {
	case 1:
		return gameHSR, true
	case 2:
		return gameZZZ, true
	}
	return "", false
}

// importHoyoDB 匯入 HoYo.Gacha.v1.db。原檔（含 -wal、-shm）只會被複製，不會被開啟。
func (s *Store) importHoyoDB(path string) (*ImportResult, error) {
	if path == "" {
		path = defaultHoyoPath()
	}
	if st, err := os.Stat(path); err != nil || st.IsDir() {
		return nil, fmt.Errorf("找不到 HoYo 資料庫：%s", path)
	}
	tmp, err := os.MkdirTemp("", "hoyo-import-")
	if err != nil {
		return nil, fmt.Errorf("建立暫存資料夾失敗：%w", err)
	}
	defer os.RemoveAll(tmp)
	cp := filepath.Join(tmp, "copy.db")
	for _, suf := range []string{"", "-wal", "-shm"} {
		if _, err := os.Stat(path + suf); err != nil {
			continue
		}
		if err := copyPlain(path+suf, cp+suf); err != nil {
			return nil, fmt.Errorf("複製 HoYo 資料庫失敗：%w", err)
		}
	}
	rows, skipped, err := readHoyoCopy(cp)
	if err != nil {
		return nil, err
	}
	res := newImportResult()
	for k, n := range skipped {
		res.Skipped[k] = n
	}
	if err := s.importRows(rows, "hoyo-db", res); err != nil {
		return nil, fmt.Errorf("寫入失敗，未寫入任何資料：%w", err)
	}
	return res, nil
}

func readHoyoCopy(cp string) ([]importRow, map[string]int, error) {
	db, err := sql.Open("sqlite", "file:"+filepath.ToSlash(cp))
	if err != nil {
		return nil, nil, err
	}
	defer db.Close()
	rs, err := db.Query(`SELECT business, CAST(uid AS TEXT), id, CAST(gacha_type AS TEXT), CAST(gacha_id AS TEXT), rank_type, count,
		time, lang, name, item_type, item_id FROM HG_GACHA_RECORDS ORDER BY business, uid, id`)
	if err != nil {
		return nil, nil, fmt.Errorf("讀取 HoYo 資料庫失敗（不是 HoYo.Gacha 資料庫？）：%w", err)
	}
	defer rs.Close()
	var out []importRow
	skipped := map[string]int{}
	for rs.Next() {
		var biz, rank, cnt int
		var uid, id, gtype, tm, lang, name, itype, iid string
		var gid sql.NullString
		if err := rs.Scan(&biz, &uid, &id, &gtype, &gid, &rank, &cnt, &tm, &lang, &name, &itype, &iid); err != nil {
			return nil, nil, fmt.Errorf("讀取 HoYo 資料列失敗：%w", err)
		}
		game, ok := hoyoBusiness(biz)
		if !ok {
			skipped["business:"+strconv.Itoa(biz)]++
			continue
		}
		ms := int64(0)
		if strings.TrimSpace(tm) != "" {
			t, err := time.Parse(time.RFC3339, tm)
			if err != nil {
				return nil, nil, fmt.Errorf("HoYo 資料庫紀錄 %s（uid %s）的 time 格式錯誤：%s，未寫入任何資料", id, uid, tm)
			}
			ms = t.UnixMilli()
		}
		raw, _ := json.Marshal(map[string]any{
			"business": biz, "uid": uid, "id": id, "gacha_type": gtype, "gacha_id": gid.String,
			"rank_type": rank, "count": cnt, "time": tm, "lang": lang, "name": name,
			"item_type": itype, "item_id": iid,
		})
		out = append(out, importRow{Game: game, UID: strings.TrimSpace(uid), NativeType: gtype, PoolID: gid.String,
			RecordID: id, ItemID: iid, Name: name, ItemType: itype, Lang: lang, TimeRaw: tm, TimeMs: ms,
			Rank: rank, Count: cnt, Raw: string(raw)})
	}
	return out, skipped, rs.Err()
}
