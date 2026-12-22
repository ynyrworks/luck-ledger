package main

import (
	"errors"
	"fmt"
	"net/url"
	"strings"
	"sync"
)

type SyncStatus struct {
	Running   bool     `json:"running"`
	AccountID int64    `json:"accountId"`
	Stage     string   `json:"stage"`
	Added     int      `json:"added"`
	Error     string   `json:"error"`
	Warnings  []string `json:"warnings"`
	Finished  bool     `json:"finished"`
}

type syncer struct {
	mu    sync.Mutex
	state SyncStatus
	store *Store
}

func (s *syncer) status() SyncStatus {
	s.mu.Lock()
	defer s.mu.Unlock()
	st := s.state
	st.Warnings = append([]string(nil), s.state.Warnings...)
	return st
}

func (s *syncer) set(f func(*SyncStatus)) {
	s.mu.Lock()
	f(&s.state)
	s.mu.Unlock()
}

// start 啟動背景同步；manualU8 只在終末地帳號沒有存帳號 token 時使用，
// dataFolder 只用於絕區零與星鐵（遊戲資料夾，可空）。
func (s *syncer) start(acc Account, manualU8, dataFolder string) error {
	s.mu.Lock()
	if s.state.Running {
		s.mu.Unlock()
		return errors.New("已有同步正在進行")
	}
	s.state = SyncStatus{Running: true, AccountID: acc.ID, Stage: "準備中…"}
	s.mu.Unlock()

	go func() {
		var added int
		var err error
		if acc.Game == gameZZZ || acc.Game == gameHSR {
			added, err = s.runHoyo(acc, dataFolder)
		} else {
			added, err = s.run(acc, manualU8)
		}
		s.set(func(st *SyncStatus) {
			st.Running, st.Finished, st.Added = false, true, added
			if err != nil {
				st.Error = err.Error()
				st.Stage = "同步失敗"
			} else {
				st.Stage = "同步完成"
			}
		})
	}()
	return nil
}

func (s *syncer) stage(format string, a ...any) {
	s.set(func(st *SyncStatus) { st.Stage = fmt.Sprintf(format, a...) })
}

func (s *syncer) warn(format string, a ...any) {
	s.set(func(st *SyncStatus) { st.Warnings = append(st.Warnings, fmt.Sprintf(format, a...)) })
}

func (s *syncer) resolveU8(acc Account, manualU8 string) (string, error) {
	if acc.HasToken {
		s.stage("以帳號 token 換取抽卡 token…")
		tok, err := s.store.accountToken(acc)
		if err != nil {
			return "", fmt.Errorf("解密帳號 token 失敗（是否換了 Windows 使用者？）：%w", err)
		}
		oauth, err := grantOAuth(acc.Provider, tok)
		if err != nil {
			return "", err
		}
		uid := acc.UID
		if uid == "" {
			bs, err := bindingList(acc.Provider, oauth)
			if err != nil {
				return "", err
			}
			for _, b := range bs {
				for _, r := range b.Roles {
					if string(r.RoleID) == acc.RoleID {
						uid = string(b.UID)
					}
				}
			}
			if uid == "" {
				return "", errors.New("此帳號 token 下找不到這個角色")
			}
		}
		return u8TokenByUID(acc.Provider, uid, oauth)
	}
	manualU8 = strings.TrimSpace(manualU8)
	if manualU8 == "" {
		return "", errors.New("此帳號沒有保存帳號 token，請輸入 u8 token 或重新登入")
	}
	return decodeToken(manualU8), nil
}

// decodeToken 若貼的是 % 編碼字串則解一次；token 內部一律保持解碼狀態。
// 用 PathUnescape 而非 QueryUnescape，避免 token 中的 '+' 被當成空白。
func decodeToken(t string) string {
	t = strings.TrimSpace(t)
	if strings.Contains(t, "%") {
		if d, err := url.PathUnescape(t); err == nil {
			return d
		}
	}
	return t
}

func (s *syncer) run(acc Account, manualU8 string) (int, error) {
	u8, err := s.resolveU8(acc, manualU8)
	if err != nil {
		return 0, err
	}
	c := &gachaClient{provider: acc.Provider, serverID: effectiveServerID(acc.Provider, acc.ServerID), token: u8}
	total := 0

	save := func(kind, poolType, path string, extra url.Values, label string) error {
		known, err := s.store.knownSeqs(acc.ID, kind, poolType)
		if err != nil {
			return err
		}
		recs, ferr := c.fetchAll(path, extra, kind, poolType,
			func(seq string) bool { return known[seq] },
			func(page int) { s.stage("同步 %s：第 %d 頁（已新增 %d 筆）", label, page, total) })
		// 即使中途失敗，已抓到的資料仍先存下
		n, err := s.store.insertRecords(acc.ID, recs, "api")
		total += n
		s.set(func(st *SyncStatus) { st.Added = total })
		if err != nil {
			return err
		}
		return ferr
	}

	s.stage("取得角色卡池列表…")
	for _, pt := range c.charPoolTypes() {
		label := poolTypeName(gameEndfield, pt)
		err := save("char", pt, "/api/record/char", url.Values{"pool_type": {pt}}, label)
		if errors.Is(err, ErrTokenExpired) {
			return total, err
		}
		if err != nil {
			s.warn("%s 同步失敗：%v", label, err)
		}
	}

	s.stage("取得武器卡池列表…")
	pools, err := c.weaponPools()
	if err != nil {
		s.warn("武器卡池列表取得失敗：%v", err)
	} else {
		// 重構申領的多個池需合併查詢（pool_ids），其餘逐池查詢
		var rerunIDs []string
		for _, p := range pools {
			if p.PoolID == "" {
				continue
			}
			pt := weaponPoolType(p.PoolID, p.PoolType)
			if pt == "weapon_rerun" {
				rerunIDs = append(rerunIDs, p.PoolID)
				continue
			}
			label := p.PoolName
			if label == "" {
				label = p.PoolID
			}
			if err := save("weapon", pt, "/api/record/weapon", url.Values{"pool_id": {p.PoolID}}, label); err != nil {
				if errors.Is(err, ErrTokenExpired) {
					return total, err
				}
				s.warn("%s 同步失敗：%v", label, err)
			}
		}
		if len(rerunIDs) > 0 {
			err := save("weapon", "weapon_rerun", "/api/record/weapon",
				url.Values{"pool_ids": {strings.Join(rerunIDs, ",")}}, "重構申領")
			if err != nil {
				if errors.Is(err, ErrTokenExpired) {
					return total, err
				}
				s.warn("重構申領同步失敗：%v", err)
			}
		}
	}

	_ = s.store.touchSync(acc.ID)
	return total, nil
}
