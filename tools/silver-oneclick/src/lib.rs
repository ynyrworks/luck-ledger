// SPDX-License-Identifier: AGPL-3.0-only
//
// 本模組是以下程式的修改版（以 Rust 重新撰寫，流程與協定依原腳本）：
//   Silver Palace Tools - https://silverpalacetools.com
//   import-tracker.beta1.ps1，Copyright (C) 2026 Silver Palace Tools - https://silverpalacetools.com
//   授權 AGPL-3.0-only；依其第 7(b) 條要求保留此著作權聲明並標明出處。2026-12-22 讀取。
// 修改內容：改寫為 Rust、改為編進歐非手帳主程式、只回傳各卡池讀取授權（不複製到剪貼簿、不上傳任何網站）。
// 本模組與 Silver Palace Tools 沒有隸屬關係。授權全文見 repo 根目錄的 LICENSE。

//! 白銀之城「一鍵本機取得入口字串」核心。
//!
//! 流程（對應 beta1.ps1 於本機做的「取得入口字串」那一段）：
//!   1. local：在本機定位並驗證遊戲／SDK 保存的登入狀態、裝置碼、區域等來源。
//!   2. auth ：以本機登入狀態向官方換取可代表玩家的登入工作階段，再逐卡池
//!      以簽章請求換得各池讀取授權（grant / Bearer token）。只打官方端點。
//!   3. assemble：把 role_id、region、各池 grant 組成與 Go 直讀相容的完整字串
//!      `role_id|region|poolID:grant|...`。
//!
//! 安全不變量：
//!   - 入口字串、grant、裝置碼、UID、金鑰等敏感值只存在於記憶體，用後立即清零。
//!   - 絕不寫入檔案或 log；診斷訊息一律遮蔽，不含上述任何值。
//!   - 成功時只在 stdout 輸出「單行」完整字串，其餘輸出全走 stderr。
//!
//! 目前狀態：local 與 assemble 已完整實作並通過離線測試；auth 的官方認證
//! 握手（ECDH+AES-GCM 對 login.elementagames.com、逐池 MD5 簽章打 gacha/redirect）
//! 需要 beta1.ps1 的實作規格才能填上，詳見 `auth.rs` 的文件與 README。

pub mod error;
pub mod mask;
pub mod local;
pub mod assemble;
pub mod win;
pub mod he_crypto;
pub mod he_local;
pub mod he_sdk;
pub mod gacha;
pub mod auth;
pub mod pipeline;

pub use error::{Stage, StageError};
