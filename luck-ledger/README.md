# 歐非手帳 LuckLedger

本機的抽卡紀錄與運氣統計桌面程式（開發者說明）。給玩家看的介紹在 repo 根目錄的 [README.md](../README.md)。

這是 `endfield-gacha-go`（單檔 exe＋瀏覽器介面）的桌面重做版：Rust＋Tauri 2，前端 Svelte 5＋TypeScript。不開瀏覽器、不開本機 HTTP 伺服器。功能對照見 [FEATURES.md](FEATURES.md)，第三方聲明見 [THIRD_PARTY.md](THIRD_PARTY.md)。

## 資料放哪裡

`%LOCALAPPDATA%\LuckLedger\`

| 檔案 | 內容 |
|---|---|
| `luck_ledger.db` | 紀錄與帳號（SQLite，WAL）。憑證以 DPAPI 加密 |
| `icons\<遊戲>\` | 自動下載或從舊版搬入的角色／武器圖片快取；`icons\auto.json` 記自動下載的時間與重試狀態 |
| `settings.json`、`window.json` | 設定、視窗位置 |
| `WebView2\` | 介面的瀏覽器快取 |

第一次啟動會詢問是否匯入既有的 Go 版資料庫（只自動偵測程式旁的 `data\endfield_gacha_go.db`，其他位置用「選擇檔案」）。來源只會被複製到暫存後讀取，包含 `-wal`，不會被修改；重複匯入會自動略過已有的紀錄。

## 開發

需要 Rust、Node、pnpm、WebView2 Runtime（Windows 11 內建）。

```bash
pnpm install
pnpm tauri dev        # 開發（vite 在 :5174）
pnpm check            # svelte-check 型別檢查
pnpm test             # vitest
pnpm tauri build      # release exe＋NSIS 安裝檔
```

Rust（在 `src-tauri/`）：

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo run --example seed -- <go 版資料庫> <資料夾> [dump.json]   # 用 Go 版資料庫建一份測試資料，並可輸出統計供比對
cargo run --example demo -- <demo.json> <資料夾>                    # 把新遊戲的假資料寫進測試資料夾（截圖、退版測試用）
cargo run --release --example luck_sim -- [每格人數]                 # 模擬理論玩家，檢查運氣評價會不會隨抽數多寡偏歐或偏非（只用亂數）
```

### 測試用啟動參數

| 參數 | 作用 |
|---|---|
| `--data-dir <資料夾>` | 改用指定資料夾（同時停用單一執行個體，也不偵測真實的 Go 版資料庫） |
| `--go-db <檔案>` | 搭配 `--data-dir`：首次匯入頁只列這個資料庫 |
| `--icons-from <資料夾>` | 搭配 `--data-dir`：把這個資料夾當成「舊版留下的圖片快取」（不偵測真實路徑） |
| `--simulate <ok\|fail\|offline\|partial\|slow>` | 只在 `--data-dir` 下有效：更新、登入、白銀讀取、手動更新圖片全部改跑假流程，不連線、不寫資料，用來檢查進度、取消、失敗、離線、部分失敗的畫面。背景自動下載圖片：`offline` 時所有請求都失敗（會照實記下並安排重試）、`partial` 時真的下載但故意讓一部分失敗、其他模式不自動下載；不加這個參數才會照常自動下載 |
| `--system-theme <light\|dark>` | 佈景設為「跟隨系統」時，把系統當成淺色或深色 |
| `--offscreen` | 視窗放在所有螢幕外 |
| `--no-focus` | 顯示時不搶焦點、不出現在工作列 |
| `--size 1366x800` | 初始內部尺寸 |
| `--shots <json>` | 依序切到各頁截圖後結束。格式 `[{"route":"#/g/hsr/stats","file":"a.png","width":1366,"height":800,"scroll":-1}]`，`scroll` 負數表示捲到底；PNG 存在 json 同資料夾。其他欄位：`theme`（light／dark）、`motion`（false 關動畫）、`from`（先到這頁再切過去）、`burst`／`burstMs`（連拍影格，檢查動畫）、`actions`（截圖前的動作，見 `src/lib/types.ts` 的 `ShotAction`：點擊、輸入、等待、真實按鍵 `press`、模擬減少動態 `reducedMotion`、觸發出金動畫 `reveal`） |
| `--perf-log <檔案>` | 前端就緒時寫入 `{"readyMs":N}` |
| `--mock-base http://127.0.0.1:<埠>` | 只在 `--data-dir` 下有效：更新紀錄時終末地、米哈遊、鳴潮、明日方舟的請求都送到這個模擬伺服器，遊戲快取只在資料夾裡找（原神等讀 LocalLow 的遊戲改看資料夾裡的 `mock-locallow`）。在 `--data-dir` 下也不偵測這台電腦裝了哪些遊戲。開啟時自動更新紀錄在 `--data-dir` 下只有加了這個參數（或 `--simulate`）才會執行。測試資料夾可用 `LL_FIXTURE_DIR=<資料夾> cargo test make_autosync_fixture -- --ignored` 產生 |
| `--update-test-base http://127.0.0.1:<埠>`、`--update-test-pubkey <檔案>` | 只在 `--data-dir` 下有效：程式更新改讀這個來源的 `latest.json`、用這把測試公鑰驗證。`--data-dir` 下沒有這兩個參數就不檢查更新 |
| `--save-test <檔案\|資料夾\|cancel\|fail>` | 只在 `--data-dir` 下有效：分享卡片的「下載圖片」不開存檔對話框，直接存到這個檔案；給資料夾時依序存成 `01-預設檔名`、`02-…`；`cancel` 當作按取消；`fail` 真的寫到不存在的資料夾而失敗 |
| `--clipboard-test <資料夾\|fail>` | 只在 `--data-dir` 下有效：「複製圖片」不碰真的剪貼簿，改把圖片（一樣先轉成剪貼簿格式檢查）存成資料夾裡的 `clipboard-N.png`；`fail` 一律複製失敗 |
| `--open-log <檔案>` | 只在 `--data-dir` 下有效：分享按鈕要打開的網址逐行寫進這個檔案，不開瀏覽器 |
| `--update-ready <檔案>` | 程式更新用（由套用更新的背景程序帶入）：畫面就緒時寫入這個檔案 |

例：

```
LuckLedger.exe --data-dir D:\tmp\ll --offscreen --no-focus --shots D:\tmp\shots.json --perf-log D:\tmp\perf.json
```

截圖用 WebView2 的 CapturePreview，視窗不需要在螢幕上，也不需要焦點。真實按鍵與「減少動態效果」經 WebView2 的 DevTools Protocol 送出（測試模式才可用），同樣不需要焦點。

## 發佈新版（維護者）

1. 改 `src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`、`package.json` 的版本號，跑完上面的檢查並提交。
2. 寫一份更新內容（純文字，會顯示在程式的更新提示裡），執行 `.\scripts\release.ps1 -NotesFile notes.txt`（PowerShell 7）。
   預設只演練：建置、用 Windows 認證管理員裡的 `LuckLedger_Release` 簽章、產生 `latest.json`，列出要上傳的檔案與 SHA-256，不連 GitHub。
   建置時用 `--remap-path-prefix` 把使用者資料夾、cargo、rustup、工作區與建置輸出的路徑換成中性名稱（保留原本的 RUSTFLAGS）；簽章前檢查單一執行檔、安裝檔與解開安裝檔後的每個檔案，還含有目前的使用者名稱或使用者資料夾路徑（ASCII 與 UTF-16、正反斜線）就中止。需要 7-Zip。
3. 執行 `.\scripts\public-branch.ps1` 更新公開用的 `public` 分支：取 HEAD 的內容、去掉只給開發用的檔案，在 `public` 上加一個提交（第一次會建立沒有父提交的分支）。不會切換分支或改動工作區。確認後 `git push origin public`。
4. 加 `-Upload` 建立**草稿** Release（tag `v<版本>`，指向 `public` 的提交；`public` 還沒推上 GitHub 就中止），到 GitHub 檢查後再發佈。發佈前程式看不到這個版本。

簽章私鑰與密碼只存在發佈者電腦的 Windows 認證管理員，不在 repo、檔案、CI 或環境設定裡；公鑰在 `src-tauri/updater.pub`，編進程式。私鑰遺失就無法再發出能自動更新的版本（只能請使用者手動下載一次換了公鑰的新版）；要不要另外備份私鑰由維護者決定。

## 架構

```
src-tauri/src/
  lib.rs        視窗、單一執行個體、圖片協定 llicon://、啟動流程
  commands.rs   所有 Tauri command（前後端唯一介面）
  shell.rs      啟動參數、設定、視窗位置、截圖
  db.rs         SQLite 儲存、去重；0.5.1 加 silver_start 表（白銀之城「紀錄從第一抽開始」記號，每次開啟時建立、不升 user_version，0.5.0 仍能開）
  migrate.rs    Go 版／舊 Tauri 版資料庫唯讀匯入
  stats.rs rating.rs trend.rs players.rs up.rs games.rs record.rs   統計與評價（照 Go 版移植；白銀之城 0.5.1 起刻意不同）
  observed.rs   觀察期間評價（白銀之城）：起點明確後的抽數、出了幾次、最後墊了幾抽，與理論分布比較
  silver_kind.rs 白銀之城：沒標示限定與否的五星，計算時依官方規則判斷（不改資料庫）
  endfield.rs   終末地登入與同步
  hoyo.rs diskcache.rs   絕區零／星穹鐵道／原神同步
  wuwa.rs       鳴潮：從記錄檔或貼上的網址讀紀錄網址、同步
  arknights.rs  明日方舟（國服）：鷹角通行證登入、尋訪紀錄同步
  yostar.rs     明日方舟日英韓服：Yostar 帳號中心的尋訪紀錄（登入視窗在 commands.rs）
  detect.rs     偵測這台電腦裝了哪些遊戲（只查安裝位置，不連線）
  gameprefs.rs  側欄的遊戲清單（顯示、順序、隱藏，存在 games.json）
  silver.rs     白銀之城匯入、直讀、一鍵讀取
  silver_names.rs 白銀之城物品名稱對照（各語系名稱 → 穩定識別與繁中名）
  imports.rs    UIGF、HoYo.Gacha、異環匯出檔、AP-Url（藍色星原）、CSV 匯出與匯回
  icons.rs      圖片目錄與下載快取
  jobs.rs       背景工作、進度、取消；寫入紀錄的工作一次只跑一個，程式更新時暫停
  autosync.rs   開啟時自動更新紀錄：決定要更新哪些帳號
  updater.rs    程式更新：檢查、下載、簽章驗證、換檔與失敗回復
  share.rs      分享卡片：清掉 PNG 中繼資料、存檔、剪貼簿、社群分享網址（固定範本＋主機白名單）
  http.rs dpapi.rs
src/
  App.svelte    外框與路由（#/、#/g/<遊戲>/<stats|records|data>、#/settings、#/games）
  app.css       兩套佈景的顏色變數、共用元件樣式、各遊戲底紋
  pages/ components/ charts/
  lib/          state（全域狀態、更新佇列、出金提示）、advice（錯誤的下一步、多久沒更新）、
                records（紀錄篩選）、motion（動畫開關）、theme（佈景與對比）、shots（測試截圖腳本）、
                sharecard（分享卡片的內容）、sharedraw（用 Canvas 畫分享卡片）
```
