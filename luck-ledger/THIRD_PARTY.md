# 第三方聲明

本專案以 **AGPL-3.0-only** 授權（全文見 repo 根目錄的 [LICENSE](../LICENSE)）。下面列出移植或參考的程式、資料與圖片來源；它們各自的授權仍然有效。

## 移植的程式碼

| 來源 | 授權 | 用在哪裡 |
|---|---|---|
| [HoYo.Gacha](https://github.com/lgou2w/HoYo.Gacha)（提交 `f4ba508`） | MIT 或 Apache-2.0 | `diskcache.rs`、`hoyo.rs`、`up.rs`、`data/metadata_snapshot.json`。授權全文與檔案對照見 [third_party/hoyo-gacha/](third_party/hoyo-gacha/)。 |

## 參考後以 Rust 重寫：白銀之城一鍵讀取

`tools/silver-oneclick`（白銀之城一鍵讀取）直接編進主程式。它的做法（讀取本機登入資料、向官方登入伺服器換取授權、再向官方紀錄伺服器取得各卡池的讀取授權）參考：

- **Silver Palace Tools - https://silverpalacetools.com**
- 腳本：`import-tracker.beta1.ps1`（https://silverpalacetools.com/tracker/import/import-tracker.beta1.ps1）
- 授權：AGPL-3.0-only，Copyright (C) 2026 Silver Palace Tools - https://silverpalacetools.com
- 讀取日期：2026-12-22（SHA-256 `ab9b7e342b2c6458acdbff261df6db1d3a506303e211f03084c7dcf256803dd4` 的版本）

依該腳本依 AGPL-3.0 第 7(b) 條附加的要求，在此保留其著作權聲明並標明出處。本專案沒有照抄該腳本的程式碼，而是以 Rust 重新撰寫，因此屬於修改後的衍生作品，整個專案同樣以 AGPL-3.0-only 釋出原始碼。本專案與 Silver Palace Tools 沒有隸屬關係。

## 0.3.0 新遊戲：參考來源（2026-12-23 讀取）

| 遊戲 | 參考 | 授權 | 怎麼用 |
|---|---|---|---|
| 原神 | [HoYo.Gacha](https://github.com/lgou2w/HoYo.Gacha) | MIT 或 Apache-2.0 | 延用上面移植的程式：hk4e 的紀錄端點、遊戲資料夾位置、卡池資料快照（`data/metadata_snapshot.json` 改用其公開服務 `hoyo-gacha-v1.lgou2w.com/GachaMetadata/v2/` 的同一份資料，含原神） |
| 原神 | [EnkaNetwork/API-docs](https://github.com/EnkaNetwork/API-docs) 的 `store/gi` | 名稱屬遊戲公司 | `data/genshin_items.json`：4★ 以上角色與武器的「名稱 → 物品 ID」，用來補官方紀錄沒有的物品 ID |
| 鳴潮 | [ningnao/wuthering-waves-gacha-record](https://github.com/ningnao/wuthering-waves-gacha-record)、[GoneTone/wuthering-waves-convene-gacha-analyzer](https://github.com/GoneTone/wuthering-waves-convene-gacha-analyzer) | MIT | 只參考公開行為：記錄檔位置、紀錄網址格式、紀錄 API 的欄位、卡池類型的繁中名稱。程式自己寫 |
| 鳴潮 | 一份 GPL 授權的 PowerShell 匯入腳本 | GPL | 只看過行為（從記錄檔找網址），沒有使用程式碼 |
| 明日方舟 | [AceDroidX/arknights-gacha-export](https://github.com/AceDroidX/arknights-gacha-export) 的 API 說明 | 未標示授權 | 只參考公開的 API 行為描述（登入、查卡池、分頁），沒有使用程式碼 |
| 異環 | [Anong0u0/nte_gacha_exporter](https://github.com/Anong0u0/nte_gacha_exporter) | MIT | 依它公開的匯出格式（`nte-gacha-export` 2.0–2.2）寫讀取器，沒有使用程式碼 |

機率與保底：原神依遊戲內祈願詳情公示、鳴潮依遊戲內喚取說明（經萌娘百科「鳴潮/喚取」轉錄核對）、明日方舟依遊戲內尋訪說明；異環沒有公開機率，不評價。新遊戲沒有「玩家平均」。

## 0.4.0 新遊戲：參考來源（2026-12-23 讀取）

| 遊戲 | 參考 | 授權 | 怎麼用 |
|---|---|---|---|
| 明日方舟（日、英、韓服） | [arknights-gacha/Arknights-Global-Gacha-Helper-App](https://github.com/arknights-gacha/Arknights-Global-Gacha-Helper-App) | MIT | 只參考公開行為：三服帳號中心的主機、登入後呼叫的 `/api/user/game-list`、`/api/game/gacha-types`、`/api/game/gachas` 與分頁參數。程式自己寫 |
| 明日方舟（日、英、韓服） | [arknights-gacha/Arknights-Global-Gacha-Analyze](https://github.com/arknights-gacha/Arknights-Global-Gacha-Analyze) | MIT | 只參考回傳欄位的解讀（`at`、`charId`、`poolId`、稀有度）與卡池 ID 前綴的分類方式。程式自己寫 |
| 明日方舟（日、英、韓服） | 三服帳號中心公開的前端程式（只讀公開檔，沒有登入、沒有送帳號請求） | 屬 Yostar | 交叉核對端點、`lang` 標頭、登入失效的錯誤碼 |
| 藍色星原：旅謠 | [33kurumi/AP-Url](https://github.com/33kurumi/AP-Url) | MIT | 依它公開的紀錄檔（`lsxy-gacha-ocr` v1）與匯入 JSON 格式寫讀取器，沒有使用程式碼；它的名稱對照表只在測試用的假資料裡用過，沒有編進程式 |

機率與保底：明日方舟日英韓服沿用遊戲內尋訪說明的規則（6★ 2%，50 抽後每抽 +2%），社群 wiki（arknights.wiki.gg，經搜尋結果引用）寫法一致；藍色星原官方只公布弦定觀測「第 71 抽起機率提升、第 90 抽必得限定 5★」（官方 TapTap 公告），沒有基礎機率，不評價。

## 名稱對照資料

| 資料 | 來源 | 授權或使用條件 |
|---|---|---|
| 白銀之城角色的繁中名、英文名與頭像網址 | 白銀之城官網角色介紹頁（silverpalace.elementagames.com），2026-12-22 核對 | 遊戲公司所有；只存名稱與網址，圖片執行時才下載 |
| 白銀之城獨白（動機卡）的英文名與繁中名（5 個） | 白銀之城官網新聞（https://silverpalace.elementagames.com ，同一則公告的繁中與英文版本），2026-12-22 核對 | 名稱屬遊戲公司 |
| 白銀之城獨白的英文名與繁中名（6 個） | Silver Palace Lab（https://silverpalacelab.com）與 silverpalacecalc（https://silverpalacecalc.com）兩個非官方攻略站寫法一致者，2026-12-22 核對 | Silver Palace Lab 的 robots.txt 聲明 `ai-input=yes`，建議標示「Source: Silver Palace Lab」；名稱本身屬遊戲公司。只有單一來源的名稱不收錄 |
| 絆生的英文名 Bunsen | 同上（官網當時還沒有英文與繁中文字） | 同上 |

## 只借概念、沒有使用程式碼

bhaoo/endfield-gacha、Silver Palace Pity、HoYo.Gacha 的介面、常見抽卡追蹤網站：只參考了功能想法（跨遊戲總覽、保底計數條、出金抽數長條、抽數分布、全服平均比較、背景工作進度）。第二階段的最近出金列、首次使用引導、出金提示、紀錄日期篩選也是同類工具常見的想法，自己設計與實作。版面、文案、圖示都是自己做的；各遊戲頁的底紋是純 CSS 圖樣，沒有用任何遊戲的圖像。程式圖示（`assets/icon/`，翻開的手帳加金色四芒星）是原創，沒有用任何遊戲的標誌、角色、貨幣或卡片樣式。

## 圖片來源（執行時才下載，存在使用者電腦，不進 git、不隨程式散布）

| 遊戲 | 來源 |
|---|---|
| 終末地 | `raw.githubusercontent.com/bhaoo/ArkMetaData` |
| 星穹鐵道 | `raw.githubusercontent.com/Mar-7th/StarRailRes`（資料庫為 AGPL-3.0；只下載圖片與索引） |
| 絕區零 | `enka.network`（EnkaNetwork API-docs 的 store/zzz 索引）；邦布取自 `raw.githubusercontent.com/Gaiiiaaa-GH/ZZZdle-Assets` |
| 白銀之城 | `silverpalace.elementagames.com` 官網的公開圖片 |
| 原神 | `enka.network`（EnkaNetwork API-docs 的 store/gi 索引） |
| 鳴潮 | `api.encore.moe` 的繁中角色與武器圖鑑，圖片在 `api-v2.encore.moe`（robots.txt 允許；逐張間隔 0.3 秒） |
| 明日方舟 | 繁中名：`raw.githubusercontent.com/ArknightsAssets/ArknightsGamedata` 的台服 `character_table.json`（約 20 MB，一週最多檢查一次）；頭像：`raw.githubusercontent.com/yuanyan3060/ArknightsGameResource`（AGPL-3.0；只下載圖片） |
| 異環 | 沒有可靠的公開圖鑑，不下載 |
| 明日方舟（日、英、韓服） | 和國服共用同一份圖鑑（用角色 ID 對應），不另外下載 |
| 藍色星原：旅謠 | 沒有可靠的公開圖鑑，不下載 |

遊戲圖片的著作權屬於各遊戲公司。README 的示範截圖含遊戲角色圖，版權同樣屬於各遊戲公司。

## 相依套件

Rust（編進程式）：tauri 2（含 single-instance、dialog、opener 外掛）、rusqlite（內含 SQLite，公有領域）、reqwest、serde、serde_json、chrono、libm、regex、url、percent-encoding、base64、rand、csv、webview2-com、windows、windows-core、winreg（MIT，偵測已安裝的遊戲），以及一鍵讀取用的 p256、sha2、md-5、aes、cbc、aes-gcm、rand_core，程式更新驗證簽章用的 minisign-verify（MIT）。整個相依樹的授權為 MIT、Apache-2.0、BSD-2/3-Clause、Zlib、Unicode-3.0、Unlicense、CC0、BSL-1.0 或 MPL-2.0（cssparser、selectors 等，未標示與次要授權不相容），都可以和 AGPL-3.0 一起散布。webview2-com-sys 會靜態連結微軟 WebView2 SDK 的載入器（WebView2LoaderStatic.lib）。

前端（編進程式）：@tauri-apps/api（MIT/Apache-2.0）、svelte（MIT）。建置與測試工具：vite、vitest、typescript、svelte-check、@sveltejs/vite-plugin-svelte、@tsconfig/svelte（皆 MIT 或 Apache-2.0，不隨程式散布）。

完整清單可用 `cargo tree`、`cargo metadata` 與 `pnpm licenses list` 查詢。
