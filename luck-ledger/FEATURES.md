# 功能對照表（Go 版 → 歐非手帳）

行為基準是 `endfield-gacha-go`。標記：✅ 已做並有測試或截圖驗證；🟡 已做，但只用假資料或模擬伺服器驗證，沒有對真實服務跑過；➕ Go 版沒有、桌面版新增；⬜ 沒做。

## 遊戲與資料

| 項目 | Go 版 | 歐非手帳 | 驗證 |
|---|---|---|---|
| 四款遊戲（終末地、絕區零、星穹鐵道、白銀之城）登錄表；0.3.0 再加原神、鳴潮、明日方舟、異環；0.4.0 再加明日方舟日英韓服、藍色星原 | ✓（四款） | ✅➕ | `games::registry_matches_go` |
| 多帳號、暱稱、刪除帳號（連同紀錄） | ✓ | ✅ | 帳號表截圖 |
| UID 遮罩／顯示完整 ID 切換 | ✓ | ✅ | 截圖 |
| 統計：各卡池總抽數、保底計數（共享保底、免費抽不計、贈禮不計） | ✓ | ✅ | `stats::pity_free_and_gift`；與 Go 版同一份假資料比對 0 差異 |
| 出金紀錄、出金抽數長條、抽數分布 | ✓ | ✅ | 同上 |
| 歪／不歪（UP 判定：終末地卡池表、HoYo UP 名單） | ✓ | ✅ | `up::*`、`rating::hoyo_win_states`；比對 0 差異 |
| 運氣評價：你／玩家平均／理論值，附來源註記 | ✓ | ✅ | `rating::*`；比對 0 差異（白銀之城 0.5.1 起刻意不同，見下方 0.5.1） |
| 趨勢（日／月） | ✓ | ✅ | `trend::days_and_months`；比對 0 差異 |
| 紀錄列表：篩卡池、星級（可一鍵只看最高稀有度）、日期範圍、搜尋；全部依時間新到舊 | ✓（無日期範圍） | ✅➕ | `records.test.ts`；截圖；虛擬捲動，七千筆也順 |
| 匯出 CSV（BOM、Go 版欄位、防公式注入） | ✓ | ✅ | `imports::export_has_bom_and_guards_formulas` |
| 動畫開關 | ✓ | ✅ | 設定頁；`data-motion=off` 與系統「減少動態效果」都會停用所有動畫（`motion.test.ts`、連續影格截圖） |

## 取得紀錄

| 項目 | Go 版 | 歐非手帳 | 驗證 |
|---|---|---|---|
| 終末地：帳號 token → OAuth → u8 token 登入同步（角色池＋武器池、增量） | ✓ | 🟡 | `endfield::full_sync_against_mock`（模擬伺服器） |
| 終末地：手貼 u8 token 同步 | ✓ | 🟡 | 同上 |
| 憑證以 DPAPI 加密保存、可「忘記 token」 | ✓ | ✅ | `dpapi::roundtrip`、`db::endfield_upsert_keeps_token` |
| 絕區零／星穹鐵道：讀遊戲 webCaches 磁碟快取找網址 → getGachaLog 增量同步 | ✓ | 🟡 | `diskcache::*`、`hoyo::*`（合成快取＋模擬 API；uid 不符不寫入） |
| UIGF 匯入 | ✓ | ✅ | `imports::uigf_parse_and_import` |
| HoYo.Gacha 資料庫匯入（唯讀複本） | ✓ | ✅ | `imports::hoyo_db_copy_is_readonly` |
| 白銀之城：手填、社群備份 CSV／JSON、官方逐頁 JSON 匯入 | ✓ | ✅ | `silver::csv_and_backup`、`silver::strict_pages` |
| 白銀之城直讀：循序限速（頁 0.6 秒、池 1.5 秒）、HTTP 429 指數退避、Retry-After | ✓ | 🟡 | `silver::direct_read_with_429_and_paging`、`silver::backoff`（模擬伺服器） |
| 白銀之城一鍵讀取 | 旁邊另放 silver-oneclick.exe | 🟡 併入主程式 | 編譯通過；依規定**沒有**對真實遊戲與官方端點執行 |
| 匯入舊 Tauri 版資料庫 | ✓ | ✅ | `migrate::tauri_legacy_is_redirected` |
| 長工作進度、取消 | 部分 | ✅➕ | `jobs::runs_reports_and_cancels`；右下角工作面板 |

## 資料遷移（新）

| 項目 | 狀態 | 驗證 |
|---|---|---|
| 首次啟動歡迎頁，可匯入既有 Go 版資料庫 | ✅➕ | 截圖 |
| 自動偵測程式旁的 `data\`（0.2.2 起不再寫死任何人的本機路徑，其他位置用「選擇檔案」） | ✅➕ | 測試模式（`--data-dir`）下不偵測真實路徑，改用 `--go-db` |
| 唯讀：複製 db＋`-wal` 到暫存再讀（`-shm` 由 SQLite 重建），來源不動，暫存用完刪除 | ✅➕ | `migrate::go_v2_from_wal_is_read_only_and_dedups`（檢查來源主檔與 -wal 雜湊不變） |
| 遷移前（`pulls` 表）與遷移後（`records` 表）兩種結構 | ✅➕ | `migrate::go_v1_and_cancel`、`go_v2_*` |
| 重複匯入去重 | ✅➕ | 同上 |
| 一併複製圖片快取 | ✅➕ | 選項 |
| 使用者資料放 `%LOCALAPPDATA%\LuckLedger` | ✅➕ | — |

## 桌面體驗（新）

| 項目 | 狀態 | 說明 |
|---|---|---|
| 不開瀏覽器、不開本機 HTTP 伺服器 | ✅ | 只有 Tauri command |
| 記住視窗大小、位置、最大化；螢幕不見時拉回可見範圍 | ✅ | `shell::clamp` |
| 單一執行個體（第二次開會叫出原視窗） | ✅ | tauri-plugin-single-instance |
| 無主控台視窗 | ✅ | release 用 windows 子系統 |
| 不閃白 | ✅ | 視窗先隱藏、深色底，前端就緒才顯示（3 秒保底） |
| 載入／空白／錯誤／離線／部分失敗／取消狀態 | ✅ | 骨架、空白引導、錯誤卡都附「下一步」（`advice.ts`、`advice.test.ts`）；同一個結果只說一次：短暫提示＋就地說明 |
| 鍵盤操作 | ✅ | Alt+0～4 換頁、Ctrl+1～3 換分頁、← → 切換分頁與卡池、F5 更新（總覽是全部更新）、Ctrl+F 搜尋紀錄、Ctrl+E 匯出、Ctrl+, 設定、Esc 關對話框；所有元件可用 Tab 到達並有一致的焦點外框（以真實鍵盤事件截圖驗證）；擋掉重新整理、列印 |
| 高 DPI | ✅ | 截圖在 150% 縮放下拍攝 |
| 繁中 | ✅ | — |
| 首頁跨遊戲總覽 | ✅ | 第二階段重做：最近出金、各卡池離保底多遠、運氣、多久沒更新、全部更新 |
| 窄視窗側欄收合（< 1180px） | ✅ | 最小視窗 960×620 |
| 測試參數：`--data-dir`、`--offscreen`、`--no-focus`、`--size`、`--shots`、`--perf-log`、`--go-db`、`--icons-from`、`--simulate`、`--system-theme`、`--save-test`、`--clipboard-test`、`--open-log` | ✅ | 視窗在螢幕外、不搶焦點地啟動並截圖；`--simulate` 讓所有連線工作改跑假流程（只在 `--data-dir` 下有效） |

## 安全

| 項目 | 狀態 |
|---|---|
| CSP、`freezePrototype` | ✅ |
| 權限最小化：只開 42 個自家 command 與事件監聽，沒有檔案系統、shell、http 外掛權限（第二階段新增 `icons_sources`、`icons_import`、`icons_auto`、`icons_info`、`icons_clear`、測試用的 `test_cdp`，共 42 個） | ✅ |
| 前端只能讀取經系統對話框選過或程式偵測到的路徑 | ✅ |
| 對外連線白名單（官方端點、記錄過的圖片來源），不跟隨轉址、不走代理（白銀直讀） | ✅ `icons::only_allowed_hosts`、`hoyo::url_whitelist` |
| UID、token、入口字串不進 log 與錯誤訊息 | ✅ `http::redaction`、`endfield::expired_token_is_masked`、`silver::direct_expired_reports_without_secret` |
| 入口字串只在記憶體、用完清零 | ✅（`Access` 在 Drop 時歸零） |
| 無遙測、無自動更新 | ✅ |

## 第二階段：使用體驗（新）

| 項目 | 狀態 | 說明 |
|---|---|---|
| 首次啟動直接進總覽：找到舊版紀錄就列出筆數，一鍵搬入（連同舊版旁邊的圖片） | ✅ | 沒有另外的引導頁 |
| 角色與武器圖片預設自動下載：有紀錄的遊戲在背景抓整份公開圖鑑（紀錄多的先抓），抓到一張換一張，不擋操作 | ✅ | `icons::auto_first_launch_then_quiet`；真實網路在隔離資料夾跑過（四款 581 張約 70 秒） |
| 自動補抓：新遊戲有紀錄、或紀錄出現本機圖鑑沒有的角色／武器時立刻檢查；圖鑑更新檢查每天最多一次 | ✅ | `icons::auto_new_character_refetches_whole_catalog_without_leaking`、`icons::due_rules`；真實網路驗證過補抓 |
| 離線或失敗：顯示名稱與替代圖，不跳錯誤；5 分鐘、30 分鐘、2 小時後重試，之後一天一次 | ✅ | `icons::auto_offline_backs_off_and_recovers`、`icons::auto_partial_failure_retries_only_missing` |
| 隱私：只抓整份圖鑑裡本機缺的全部項目，不會只抓擁有的角色；請求不帶 UID、token 或紀錄 | ✅ | 同上測試比對「擁有的角色不同，送出的請求完全相同」 |
| 本機有舊版留下的圖片快取時先搬（不連線），再檢查圖鑑 | ✅ | `icons::auto_imports_old_cache_first_and_usage_clear` |
| 設定頁：「自動下載圖片」開關（預設開）、立即更新、從資料夾匯入、清除快取、占用空間、各款狀態與下次重試時間 | ✅ | `icons::auto_switched_off_does_nothing`；關閉時不連線也不建立任何檔案 |
| 紀錄沒有名稱時用圖鑑名稱顯示 | ✅ | 只影響顯示，不影響統計 |
| 總覽：最近出金（跨遊戲）、各卡池保底條（含軟保底刻度）、運氣、多久沒更新、全部更新 | ✅ | 1366×800 一個畫面看完四款 |
| 全部更新：一款接一款更新終末地、絕區零、星穹鐵道；逐款顯示結果與下一步 | 🟡 | 用模擬模式驗證流程；白銀之城不在此列，只能自己到該頁按 |
| 統計頁：結論（運氣、最近出金、比例）→ 一次看一個卡池 → 趨勢；對照表與來源收合 | ✅ | 計算與來源文字未改，Go 比對 0 差異 |
| 綜合評價：總覽與統計頁共用同一套挑選規則（優先主要限定角色池，樣本不足才依顯示順序改用其他池），兩處都標出卡池 | ✅ | `headline::*`、`commands::overview_and_stats_page_show_the_same_rating`；這一項刻意與 Go 版不同（Go 版取樣本數最多的池），比對時另外列出，各池本身的數字仍 0 差異 |
| 白銀之城稀有度圓環：3★ 是 0 而有「3★ 或 4★」時不顯示「3★ 0」 | ✅ | `rarity.test.ts` |
| 圖表：參考線文字移到圖右側（不再壓到長條）；長條、圓環、分布、趨勢有進場動畫 | ✅ | 連續影格截圖 |
| 出金動畫：更新後多了最高稀有度時亮出（最多 3 個），可點掉、會自己收起 | ✅ | 連續影格截圖；動畫關閉時只安靜出現 |
| 更新與匯入頁：最常用的動作放最上面，其餘收在「其他方式」 | ✅ | 四款遊戲同一個版型 |
| 佈景：跟隨系統／淺色／深色，標題列一起換 | ✅ | `theme.test.ts` 檢查兩套佈景的對比（文字 ≥ 4.5:1、圖形 ≥ 3:1） |
| 各遊戲氛圍：主色＋純 CSS 底紋（斜紋、網點、星點、弧線） | ✅ | 不使用任何遊戲圖像或標誌 |

## 0.3.0：更多遊戲（新）

| 項目 | 驗證 |
|---|---|
| 原神：讀遊戲網頁快取的紀錄網址 → hk4e getGachaLog；角色池 301 與 400 合併計算、保留原池別判定 UP；第一次讀取依官方 UID 建帳號 | 🟡 `hoyo::genshin_first_sync_creates_account_and_merges_400`、`up::genshin_second_banner_uses_original_type`（合成快取＋模擬 API） |
| 原神：UIGF v4 hk4e、HoYo.Gacha 資料庫匯入；空的物品 ID 用名稱補上 | ✅ `imports::uigf_parse_and_import`、`imports::hoyo_db_copy_is_readonly` |
| 鳴潮：讀 Client.log／debug.log 裡的紀錄網址或貼上網址 → 官方紀錄 API；主機白名單、玩家不符不寫入、時間＋同秒序號當唯一 ID | 🟡 `wuwa::*`（模擬伺服器） |
| 明日方舟（國服）：鷹角通行證 → 綁定角色 → 官網登入 → 尋訪紀錄分頁；token 以 DPAPI 保存；錯誤訊息不含 token | 🟡 `arknights::login_and_sync_against_mock`、`arknights::errors_are_redacted` |
| 異環：NTE Gacha Exporter JSON 匯入（驗證格式與版本、不認得的卡池整份不匯入） | ✅ `imports::nte_export_import` |
| 本程式 CSV 匯回（終末地、白銀之城以外） | ✅ `imports::backup_csv_round_trip` |
| 運氣評價：原神、鳴潮、明日方舟（附來源與日期）；異環不評價 | ✅ `rating::*` |
| 圖片：原神（Enka）、鳴潮（Encore）、明日方舟（台服資料表＋頭像庫，一週檢查一次） | ✅ `icons::new_game_catalogs_offline`；實際下載只在測試資料夾跑過 |
| 偵測已安裝的遊戲（安裝清單、Steam、Epic、LocalLow 資料夾名稱），不連線 | ✅ `detect::*`；在本機唯讀確認過 |
| 側欄與總覽只顯示有紀錄／偵測到／自己加入的遊戲，可隱藏與排序；設定存在 games.json | ✅ `gameprefs::*`；截圖 |
| 開啟時自動更新：新遊戲要使用者自己成功更新過一次才加入，可逐款關閉 | ✅ `autosync::new_games_wait_for_first_manual_update` |

## 0.4.0：明日方舟日英韓服、藍色星原（新）

| 項目 | 驗證 |
|---|---|
| 明日方舟日英韓服：程式開的登入視窗（沒有 IPC 權限、只能停在該服帳號中心、不能另開視窗、獨立的 WebView2 資料夾）→ 讀登入 cookie → 帳號中心尋訪紀錄分頁 | 🟡 `yostar::login_sync_dedup_and_ids`、`yostar::navigation_whitelist`；模擬帳號中心端到端：頁面呼叫本程式指令被拒、window.open 回傳 null、跨主機導覽被擋、紀錄寫入 |
| 去重（時間＋同一次十連內的順序）、時區不影響時間與 ID | 🟡 `yostar::login_sync_dedup_and_ids`、`yostar::time_and_id_do_not_depend_on_timezone` |
| 登入失效（HTTP 401／403、帳號中心的登出錯誤碼）→ 清掉保存的 cookie、請使用者重新登入；錯誤訊息不含 cookie | 🟡 `yostar::expired_session_and_redaction` |
| 清除 Yostar 登入：清 cookie、清登入視窗的瀏覽資料、刪資料夾（鎖住時下次開啟再刪） | 🟡 模擬端到端 |
| 日英韓服與國服分開存（伺服器欄位不同）、名稱與頭像用國服的繁中圖鑑以角色 ID 對應 | ✅ `games::registry_matches_go`；截圖 |
| 藍色星原：AP-Url 紀錄檔與匯入 JSON 匯入；待確認的列略過並告知筆數，不猜抽數 | ✅ `imports::apurl_records_and_example` |
| 運氣評價：明日方舟日英韓服（「其他尋訪」不評價）；藍色星原不評價 | ✅ `rating::*` |

## 0.5.0：分享卡片（新）

| 項目 | 驗證 |
|---|---|
| 各遊戲頁面的「分享」：直式 1080×1920、橫式 1200×675，深淺兩色；內容取自帳號摘要（總抽數、最高稀有度數量、平均、綜合評價、最近出金）與趨勢（統計期間），不另外計算 | ✅ `sharecard.test.ts`；十款遊戲 × 兩種版型 × 兩種顏色的假資料圖片 |
| 資料很少、沒有出金、沒有時間、沒有圖片、名字很長、沒有評價（樣本不足與官方沒公開機率分開說明） | ✅ `sharecard.test.ts`（含排字）；截圖 |
| 預覽與存出的圖是同一份 PNG；角色圖片從本機圖片快取載入（帶 CORS，畫布不會被汙染）；萬一無法匯出就改用名字首字重畫 | ✅ release 建置實測 |
| 下載圖片（存檔對話框、取消、失敗）、複製圖片（DIB＋PNG 兩種格式，放完再確認；失敗不顯示成功） | ✅ `share::png_metadata_is_removed`、`sharecard.test.ts`；替身參數 `--save-test`、`--clipboard-test`；真的剪貼簿驗證一次（`share::real_clipboard_roundtrip`，先保存再還原） |
| 社群：LINE、Facebook、X、Threads 先複製圖片再打開發文頁；Discord 只複製。網址由後端固定範本組成（只接受遊戲代號、數字與評價名稱），只開 `x.com`、`www.threads.com`、`social-plugins.line.me`、`www.facebook.com` | ✅ `share::urls_are_encoded_and_whitelisted`、`share::whitelist_rejects_other_hosts`、`share::text_rejects_free_form_values`；`--open-log` 攔下網址核對 |
| 隱私：卡片、檔名、分享文字與 PNG 中繼資料不含 UID、帳號、路徑、token；暱稱預設不放 | ✅ `sharecard.test.ts`、`share::file_name_has_no_account`、`share::png_metadata_is_removed` |

## 0.5.1：白銀之城運氣評價修正（新）

| 項目 | 驗證 |
|---|---|
| 三種機率模型（限時劇目、限時獨白、固定池）都校準到官方綜合機率 1.4%／1.5%／1.8%（誤差 0.005 個百分點內），官方公布的「第 99／79 抽達到多少」也對得上；說明分開寫官方數字與推算的曲線 | `rating::consolidated_matches_official` |
| 改用觀察期間評價：從可確定的起點算起的抽數、出了幾次、最後一次之後墊了幾抽，和理論分布比較（中位百分位，任何抽數下理論平均都是 50） | `observed::*`（含窮舉驗證平均剛好 50）、`rating::silver_window_rating_is_unbiased_in_a_small_simulation`；完整模擬表見 `examples/luck_sim.rs` |
| 紀錄起點：全部來自官方紀錄頁、都有時間，而且（a）曾完整讀到最後一頁、當時最早一筆還在安全天數內（資料庫記下「紀錄從第一抽開始」，之後不再受天數影響），或（b）沒有記號時最早一筆還在官方可查的期間內（166 天），才從第一抽算，否則照舊丟掉第一段 | `rating::silver_start_is_only_trusted_for_official_recent_records`、`rating::silver_start_marker_replaces_the_day_limit_only_when_it_still_matches` |
| 起點記號：一鍵讀取／直讀完整讀到最後一頁、逐頁匯入（每頁都要到齊）才記；中途停止、最早一筆超過安全天數、卡池混有非官方來源都不記；之後的讀取不會清掉；刪帳號一起刪；記號記的最早一筆和現在對不上就不算 | `silver::complete_read_marks_the_start_and_early_stop_does_not`、`silver::strict_pages_import_marks_the_start_but_csv_does_not`；新表 `silver_start` 每次開啟時建立、不升資料庫版本，0.5.0 實測仍能開同一個資料庫、記號保留（截圖） |
| 官方紀錄沒標示限定與否的五星（level 3），計算時依官方規則判斷、不改資料庫：限時劇目的常駐角色算非限定；第一期（到 2027-01-04 11:59:59）的灰姑娘、石中流火之謎算限定；同一個卡池已有名稱可確認的限定被官方標成限定時，其他官方來源、沒標示的算非限定；都不符合才當不明並切段。圓餅圖、次數、說明文字、上次限定後抽數、紀錄列表都用同一個判斷 | `silver_kind::*`、`db::silver_unlabeled_five_stars_in_old_records_are_judged_at_compute_time`（舊紀錄、英文名與中文名、真的不明仍切段）；「有歪」模擬見 `examples/luck_sim.rs` |
| 無法判斷限定與否的五星會把期間切開；歪（非限定）不切 | `rating::silver_unknown_five_star_splits_the_window_and_off_banner_does_not` |
| 樣本不足門檻改成「從起點算起滿一輪保底」（限時劇目 100 抽、其他 80 抽），沒有可確定的起點時照實說明 | `rating::silver_sample_threshold_is_one_full_pity`；`format.test.ts` |
| 12/19 修正前剛好 90／70 抽出的限定五星：評價說明提醒並附官方公告，不調整分數 | `rating::silver_glitch_notice_only_for_exact_interval_before_the_fix` |
| 白銀之城不再拿 SilverPalaceTools 的平均抽數當對照，只附連結與原因 | 截圖 |
| 舊資料庫（沒有官方來源標記的紀錄）照常開啟與評價 | `db::silver_old_records_still_open_and_rate` |

## 沒做到／待下一階段

| 項目 | 說明 |
|---|---|
| 真實服務驗證 | 終末地同步、HoYo 同步（含原神）、鳴潮、明日方舟（各服）、白銀直讀與一鍵讀取依規定只用模擬伺服器或模擬模式測過，第一次真實使用時要留意 |
| 明日方舟日英韓服的稀有度欄位 | 參考專案兩處寫法不同（`rarity` 從 0 起算的數字、`star` 字串），兩種都接受；真實回應還沒看過 |
| 明日方舟台服 | 只有貼瀏覽器 Cookie 的單一來源，先不做 |
| 鳴潮加密記錄檔 | 新版遊戲的 Client.log 可能是加密格式，本程式不解；讀不到時請貼上紀錄網址 |
| 新遊戲的 UP 判定 | 鳴潮、明日方舟（各服）、異環、藍色星原沒有可靠的卡池資料，不歪率顯示「未知」 |
| 新遊戲的玩家平均 | 還沒有可核對的來源，不顯示 |
| 其他遊戲的評價偏差 | 其他遊戲仍只算完整間隔，抽數少時會偏歐；0.5.1 只量了偏差（見報告），沒有改 |
| 安裝檔簽章 | 沒有程式碼簽章，SmartScreen 會提示 |
| Windows 內建的分享視窗、巴哈姆特 | 分享視窗沒有加：WebView2 的 Web Share 要 Windows 11 22H2 以後才會出現分享視窗，原生介面需要視窗在前景、測試時一定會跳出系統視窗搶焦點，而且電腦上多數社群不是分享目標；巴哈姆特沒有官方分享網址，發文頁要先選看板，先不放 |
| macOS／Linux | 只做 Windows |
| 自動更新 | 依規定不做 |
