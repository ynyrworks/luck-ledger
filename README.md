<p align="center"><img src="luck-ledger/assets/icon/b-sparkle.svg" width="96" alt="歐非手帳圖示"></p>

# 歐非手帳 LuckLedger

把抽卡紀錄存在自己電腦裡的桌面小工具：看保底、出金紀錄、每次出金花了幾抽，以及「依官方公布的機率，你算歐還是非」。

支援 **明日方舟：終末地**、**絕區零**、**崩壞：星穹鐵道**、**白銀之城**。只有 Windows 版。

> 非官方工具，與各遊戲公司無關。紀錄存在你的電腦，作者沒有伺服器，也收不到你的任何資料。

![總覽](luck-ledger/assets/readme/overview.png)

## 功能

| | 終末地 | 絕區零 | 星穹鐵道 | 白銀之城 |
|---|:-:|:-:|:-:|:-:|
| 取得紀錄 | 帳號登入後按「更新紀錄」 | 遊戲內開過紀錄頁後按「更新紀錄」 | 同左 | 一鍵讀取（見下方說明）或匯入 |
| 匯入其他工具的檔案 | 舊版本程式的資料庫 | UIGF、HoYo.Gacha | UIGF、HoYo.Gacha | Silver Palace Pity 匯出、逐頁官方回應、自己填 |
| 保底計數、出金紀錄、抽數分布 | ✓ | ✓ | ✓ | ✓ |
| 不歪率（UP 判定） | ✓ | ✓ | ✓ | ✓（限時劇目、限時獨白） |
| 運氣評價、與玩家平均比較 | ✓ | ✓ | ✓ | ✓ |
| 角色與武器頭像 | ✓ | ✓ | ✓ | 只有角色（獨白目前沒有公開圖片來源） |

其他：紀錄搜尋與篩選（卡池、稀有度、日期）、匯出 CSV、深淺兩種佈景、UID 預設遮蔽、鍵盤操作（Alt+0～4 換頁、F5 更新、Ctrl+F 搜尋）。

| 統計 | 紀錄 |
|---|---|
| ![統計](luck-ledger/assets/readme/stats.png) | ![紀錄](luck-ledger/assets/readme/records.png) |

截圖用的是假資料，UID 已遮蔽。截圖裡的角色頭像版權屬各遊戲公司。

## 下載與第一次使用

到 [Releases](https://github.com/ynyrworks/luck-ledger/releases) 下載其中一個：

- `LuckLedger_x.y.z_x64_portable.exe`：免安裝版（單一執行檔），放在任何資料夾雙擊就能用，檔名可以自己改。
- `LuckLedger_x.y.z_x64-setup.exe`：安裝版，裝在目前使用者底下，不需要系統管理員權限。

需要 **Microsoft Edge WebView2 Runtime**。Windows 11 已內建；Windows 10 通常也已經有。沒有的話，免安裝版會跳出說明視窗，請到微軟官網下載「WebView2 Runtime 常青版」，或改用安裝版（安裝時會自動補上）。不需要另外安裝 VC++ 執行階段。

第一次開啟會直接進「總覽」。到左邊選一款遊戲 →「更新與匯入」，照畫面上的步驟做一次，之後開啟程式時會在背景自動更新紀錄（見下方「開啟時自動更新紀錄」），也可以隨時按「更新紀錄」。角色圖片會在背景自動下載，不用另外操作。還沒加入任何帳號時，程式不會連到任何遊戲伺服器。

### Windows 跳出「Windows 已保護您的電腦」

程式沒有購買程式碼簽章，第一次開啟時 SmartScreen 可能會擋。確認檔案是從本專案的 Releases 下載的之後，按「其他資訊」→「仍要執行」。Releases 頁面會附上每個檔案的 SHA-256，可以用 PowerShell 的 `Get-FileHash 檔名` 對照。

## 各遊戲怎麼更新紀錄

**終末地**：第一次要加入帳號。在程式裡按「開啟登入頁」用瀏覽器登入官方帳號，再按「開啟憑證頁」，把頁面上的整段文字貼回程式。這段文字（帳號 token）等同登入憑證，程式用 Windows 的加密（DPAPI）存在本機；之後按「更新紀錄」就好。擔心外洩時，到官方使用者中心登出所有裝置就會失效。

**絕區零、星穹鐵道**：先在遊戲裡打開一次抽卡紀錄頁（調頻／躍遷畫面裡的紀錄），再回程式按「更新紀錄」。程式從遊戲在本機留下的網頁快取找出紀錄網址。找不到遊戲時可以手動指定遊戲資料夾。也可以匯入 UIGF 或 HoYo.Gacha 的檔案。

**白銀之城**：先在這台電腦登入遊戲，再按「一鍵讀取」；只有你按下時才會執行，不會自動或定時讀取。不想用一鍵讀取的話，可以在「其他方式」匯入 Silver Palace Pity 的匯出檔、官方的逐頁回應，或自己填。

### 開啟時自動更新紀錄

開啟程式、畫面出來之後，會在背景依序更新終末地、絕區零、星穹鐵道的紀錄，總覽上方顯示小小的進度，可以按「取消更新」。

- 只更新已經加入、而且還能用的帳號（每款是總覽上顯示的那個帳號）。距離上次成功更新不到 1 小時就略過；失敗了這次開啟也不會一直重試。
- 有新紀錄就更新數字，出金照樣跳出提示；沒有新紀錄不打擾。授權過期、找不到遊戲快取、沒有網路時，只在該遊戲的卡片上寫下一步該怎麼做，不跳錯誤視窗。
- 和手動更新、匯入、一鍵讀取、程式更新不會同時寫入；同一個帳號不會重複更新。
- 白銀之城的一鍵讀取不包含在內，一定要自己按。
- **帳號風險**：自動更新會在你開啟程式時連到這三款遊戲的官方伺服器，也算是自動化工具。官方不允許自動化工具，有帳號被處分的可能；不想承擔，就到「設定 → 自動更新」關掉「開啟時自動更新紀錄」，或只關掉某一款。

### 白銀之城一鍵讀取

- **帳號風險**：這不是官方提供的功能。官方禁止使用自動化工具，使用一鍵讀取有帳號被處分的可能。能接受這個風險再使用；不想承擔，就改用上面的匯入檔案。
- **它做什麼**：讀取你電腦上遊戲留下的登入資料，連線遊戲官方伺服器（`login.elementagames.com`、`pd-release-<地區>-gacha.silverpalacegame.com`）換取讀取授權，再取回抽卡紀錄。授權字串只放在記憶體、用完清除，不寫檔；紀錄與登入資料不會傳給作者或任何第三方。讀取時每頁間隔 0.6 秒、卡池間隔 1.5 秒，遇到官方限流會自動放慢。
- **參考來源**：做法參考 [SilverPalaceTools](https://silverpalacetools.com) 的 `import-tracker.beta1.ps1`（AGPL-3.0-only，Copyright (C) 2026 Silver Palace Tools - https://silverpalacetools.com，2026-12-22 讀取），本專案以 Rust 重寫。本專案與該站沒有隸屬關係。
- **名稱語系**：一鍵讀取目前拿到的是英文名稱（例如 Gratia），程式會對照成繁中名稱（庫拉蒂）並顯示頭像；對照表裡沒有的物品保留原名，不自行翻譯。搜尋時英文原名也搜得到。

## 程式更新

程式開啟後會在背景檢查有沒有新版本（一天最多一次，可在「設定 → 自動更新」關掉，或按「立即檢查」）。

- 有新版時，畫面上方出現提示，顯示版本與更新內容。按「更新並重新啟動」才會下載；也可以選「稍後」或「略過這一版」。更新紀錄、匯入或讀取進行中時不能更新。
- 更新檔只從本專案的 GitHub Releases 下載，下載後用程式內建的公鑰驗證簽章；簽章不符、檔名或版本對不上、版本比目前舊、網址不是本專案的 Releases，一律拒絕。只走 HTTPS。
- 更新前會先把資料庫備份到 `backup\`。新版沒有正常開啟時，會自動回到原本的版本並還原資料庫。
- 免安裝版更新後仍是同一個檔案、在同一個位置，不會變成安裝版；安裝版會用新版安裝檔更新原本的安裝。程式所在的資料夾不能寫入時（例如放在唯讀位置），會說明原因並附上下載頁連結，請手動下載。

## 資料存在哪裡

全部在 `%LOCALAPPDATA%\LuckLedger\`（在檔案總管網址列貼上這段就能打開）：

| 檔案 | 內容 |
|---|---|
| `luck_ledger.db` | 抽卡紀錄與帳號（SQLite）。終末地的帳號 token 以 DPAPI 加密，只有這台電腦的這個 Windows 帳號解得開 |
| `icons\` | 自動下載的角色與武器圖片 |
| `settings.json`、`window.json` | 設定與視窗位置 |
| `update\`、`backup\` | 程式更新的暫存檔與紀錄、更新前的資料庫備份（最多留 5 份） |
| `WebView2\` | 介面的瀏覽器快取 |

- **備份**：關閉程式後，複製整個 `LuckLedger` 資料夾。還原時放回原位即可。加密過的帳號 token 換電腦或換 Windows 帳號後無法解開，重新加入帳號就好，紀錄不受影響。
- **移除**：安裝版從「設定 → 應用程式」解除安裝；免安裝版直接刪掉 exe。兩種都**不會**刪除紀錄，要連紀錄一起刪，請手動刪掉上面的資料夾。

## 隱私：程式會連到哪裡

程式在你自己的電腦上執行，沒有作者的伺服器，不做使用統計；紀錄與登入資料不會傳給作者或任何第三方。只有下面這些連線：

| 什麼時候 | 連到 | 送出什麼 |
|---|---|---|
| 終末地加入帳號、更新紀錄（含開啟時自動更新） | 鷹角官方：`as.*`、`binding-api-account-prod.*`、`u8.*`、`ef-webview.*`（國際服是 gryphline.com、國服是 hypergryph.com 底下的這些主機） | 你的帳號 token 與換得的抽卡授權 |
| 絕區零、星穹鐵道更新紀錄（含開啟時自動更新） | 米哈遊官方：`public-operation-nap(-sg)`、`public-operation-hkrpg(-sg)`（hoyoverse.com／mihoyo.com） | 遊戲紀錄頁網址裡的授權（authkey） |
| 白銀之城一鍵讀取 | `login.elementagames.com`、`pd-release-<地區>-gacha.silverpalacegame.com` | 本機登入資料換得的授權 |
| 檢查與下載程式更新 | `github.com`（本專案的 Releases；檔案會轉址到 `objects.githubusercontent.com` 或 `release-assets.githubusercontent.com`） | 只有一般的 HTTPS 請求與程式版本（User-Agent），不帶 UID、紀錄或任何裝置識別 |
| 背景下載圖片 | `raw.githubusercontent.com`、`enka.network`、`silverpalace.elementagames.com` | 不帶任何帳號或紀錄資料；一律下載整份公開圖鑑，不會只抓你擁有的角色（避免透露持有內容） |

按「開啟登入頁」「開啟憑證頁」時，是用你的預設瀏覽器開官方網頁，不經過本程式。開啟時自動更新紀錄與自動檢查程式更新可以在「設定 → 自動更新」關掉；圖片自動下載可以在「設定 → 角色與武器圖片」關掉。

## 運氣評價怎麼算

- 每次出金所用的抽數，和「依官方公布的機率與保底規則推得的理論分布」比較，算出你贏過多少比例的理論玩家（0–100）。
- 95 以上「歐皇」、80 以上「歐洲人」、60 以上「小歐」、40 以上「平均水準」、20 以上「小非」、5 以上「非洲人」，再低是「非酋」。
- 至少要有 3 次完整的出金間隔才評價；樣本少時數字起伏很大，看看就好。
- 官方只公布綜合機率時，程式用綜合機率反推軟保底的增幅，與實際規則可能有出入。每個模型都標了來源與日期。
- 「玩家平均」取自公開的抽卡統計網站，是內建的快照，不會即時更新，也不代表全部玩家。
- 不歪率需要知道每個卡池的 UP 角色；終末地依內建的卡池表判斷，新卡池上線後可能暫時顯示「未知」。

## 圖片與版權

遊戲名稱、角色名稱與圖片的著作權屬於各遊戲公司。圖片在執行時從下面的公開來源下載，只存在你的電腦，不包含在程式或安裝檔裡：終末地 [bhaoo/ArkMetaData](https://github.com/bhaoo/ArkMetaData)、星穹鐵道 [Mar-7th/StarRailRes](https://github.com/Mar-7th/StarRailRes)、絕區零 [EnkaNetwork/API-docs](https://github.com/EnkaNetwork/API-docs) 與 [Gaiiiaaa-GH/ZZZdle-Assets](https://github.com/Gaiiiaaa-GH/ZZZdle-Assets)、白銀之城官網。白銀之城獨白的繁中名稱只收錄能確認的 11 個：5 個出自[白銀之城官網](https://silverpalace.elementagames.com)同一則公告的繁中與英文版本，6 個是 [Silver Palace Lab](https://silverpalacelab.com) 與 [silverpalacecalc](https://silverpalacecalc.com) 兩個非官方攻略站一致的寫法（2026-12-22 核對）。其他獨白顯示遊戲紀錄裡的原名，不自行翻譯。名稱是編進程式的，程式不會連線到這些攻略站。

程式圖示是原創，沒有使用任何遊戲的角色、標誌或素材。

## 非官方聲明與帳號風險

本程式是個人製作的非官方工具，與鷹角網路／Gryphline、米哈遊／HoYoverse、白銀之城的開發與營運公司都沒有關係。讀取紀錄用的是各遊戲官方網頁或登入資料本來就會用到的連線，但這些都不是對外公開的介面，隨時可能改變或失效。開啟時自動更新紀錄與白銀之城一鍵讀取都屬於自動化工具，官方不允許，有帳號被處分的可能；能接受再使用。使用本程式造成的任何損失（包括帳號處分），由使用者自行承擔。

## 從原始碼建置

需要 Windows、Rust（stable）、Node.js 與 pnpm。

```bash
cd luck-ledger
pnpm install
pnpm tauri build      # 產出 src-tauri/target/release/LuckLedger.exe 與 NSIS 安裝檔
```

開發、測試與架構說明見 [luck-ledger/README.md](luck-ledger/README.md)，功能清單見 [luck-ledger/FEATURES.md](luck-ledger/FEATURES.md)。

### repo 裡的其他資料夾（舊版）

| 資料夾 | 說明 |
|---|---|
| `luck-ledger/` | **目前的版本**（Tauri 2＋Svelte 5） |
| `tools/silver-oneclick/` | 白銀之城一鍵讀取模組，編進目前的版本 |
| `endfield-gacha-go/` | 舊版：Go 單檔 exe＋瀏覽器介面 |
| `endfield-gacha-tauri/` | 舊版：最早的終末地桌面版 |
| `endfield-gacha-tracker/` | 舊版：Python 原型 |

舊版不再更新。

## 授權

本專案以 [AGPL-3.0-only](LICENSE) 授權。因為白銀之城一鍵讀取參考了 AGPL-3.0-only 的程式並以 Rust 改寫，整個專案採用同一授權；修改或散布本程式時，請一併提供原始碼並保留著作權與出處聲明。

移植與參考的第三方程式（HoYo.Gacha，MIT／Apache-2.0；SilverPalaceTools，AGPL-3.0-only）與相依套件的授權見 [luck-ledger/THIRD_PARTY.md](luck-ledger/THIRD_PARTY.md)。
