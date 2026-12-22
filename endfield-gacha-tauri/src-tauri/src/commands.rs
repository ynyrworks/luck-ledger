//! Tauri IPC 命令

use crate::{api, db::{Database, Pull}, logparser, statistics};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{Emitter, State};
use urlencoding::decode as url_decode;

pub type Db = Arc<Database>;

fn mask_token(s: &str) -> String {
    if s.len() <= 8 { return s.to_string(); }
    format!("{}{}", &s[..8], "*".repeat(s.len().min(20) - 8))
}

// ── 自動偵測 ──────────────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
pub struct DetectResult {
    pub token:     String,
    pub server_id: String,
}

#[tauri::command]
pub fn detect_token() -> Result<DetectResult, String> {
    logparser::auto_detect()
        .map(|info| DetectResult { token: info.token, server_id: info.server_id })
        .ok_or_else(|| {
            let paths = logparser::list_known_log_paths();
            format!(
                "未找到有效的 Token。\n\n\
                 已掃描的日誌路徑：\n{}\n\n\
                 請確認：\n\
                 1. 已在遊戲內開啟「尋訪詳情」頁面\n\
                 2. 若 1.1 版本後日誌不再記錄 URL，請改用手動貼上 Token",
                paths.join("\n")
            )
        })
}

#[tauri::command]
pub fn scan_log_path(path: String) -> Result<DetectResult, String> {
    logparser::scan_custom_path(&path)
        .map(|info| DetectResult { token: info.token, server_id: info.server_id })
        .ok_or_else(|| format!("在 {path} 中找不到有效的 Token。"))
}

// ── 同步 ──────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct SyncOptions {
    pub token:        String,
    pub server_id:    String,
    pub uid:          String,
    pub account_name: String,
    pub mode:         String, // "full" | "incremental"
    pub lang:         String,
}

#[derive(Debug, Serialize)]
pub struct SyncResult {
    pub total_inserted: usize,
    pub pool_results:   Vec<PoolSyncResult>,
    pub errors:         Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct PoolSyncResult {
    pub pool_type: String,
    pub inserted:  i32,
    pub error:     Option<String>,
}

#[tauri::command]
pub async fn sync_gacha(
    opts:   SyncOptions,
    db:     State<'_, Db>,
    window: tauri::Window,
) -> Result<SyncResult, String> {
    // 標準化 token：若使用者貼入的是 URL-encoded 形式（含 %2F 等），先解碼一次，
    // 讓 api.rs 統一以 decoded 形式接收、再由 url_encode 精確重新編碼。
    let raw_input = opts.token.trim();
    let token = if raw_input.contains('%') {
        url_decode(raw_input)
            .map(|s| s.into_owned())
            .unwrap_or_else(|_| raw_input.to_string())
    } else {
        raw_input.to_string()
    };

    let server_id = if opts.server_id.is_empty() { "3".to_string() } else { opts.server_id };
    let uid = if opts.uid.is_empty() { format!("user_{}", &mask_token(&token)) } else { opts.uid };
    let name = if opts.account_name.is_empty() {
        format!("帳號_{uid}")
    } else {
        opts.account_name.clone()
    };
    let lang = if opts.lang.is_empty() { "zh-tw".to_string() } else { opts.lang };

    db.upsert_account(&name, &uid, &server_id, &mask_token(&token))
        .map_err(|e| e.to_string())?;

    let pool_types = api::all_pool_keys();

    let notify: api::NotifyFn = {
        let w = window.clone();
        Box::new(move |msg: &str| {
            let _ = w.emit("sync-progress", msg);
        })
    };
    let notify = Arc::new(notify);

    let mut pool_results = Vec::new();
    let mut total_inserted = 0usize;
    let mut errors = Vec::new();

    for pt in &pool_types {
        let result = if opts.mode == "incremental" {
            let max_seq = db.get_max_seq_id(&uid, pt).unwrap_or(None);
            if let Some(sid) = max_seq {
                api::fetch_incremental(&server_id, &token, pt, &lang, &sid, Some(&*notify)).await
            } else {
                api::fetch_all(&server_id, &token, pt, &lang, Some(&*notify)).await
            }
        } else {
            api::fetch_all(&server_id, &token, pt, &lang, Some(&*notify)).await
        };

        match result {
            Ok(raw_list) => {
                let pulls: Vec<Pull> = raw_list.iter().map(|r| Pull {
                    uid:       uid.clone(),
                    server_id: server_id.clone(),
                    pool_type: pt.clone(),
                    seq_id:    r.seq_id.clone(),
                    char_id:   r.char_id.clone(),
                    char_name: r.char_name.clone(),
                    rarity:    r.rarity,
                    is_new:    r.is_new,
                    gacha_ts:  r.gacha_ts.clone(),
                    pool_id:   r.pool_id.clone(),
                    pool_name: r.pool_name.clone(),
                    raw_json:  serde_json::to_string(r).unwrap_or_default(),
                }).collect();

                match db.insert_pulls(&pulls) {
                    Ok(n) => {
                        total_inserted += n;
                        pool_results.push(PoolSyncResult { pool_type: pt.clone(), inserted: n as i32, error: None });
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        errors.push(msg.clone());
                        pool_results.push(PoolSyncResult { pool_type: pt.clone(), inserted: -1, error: Some(msg) });
                    }
                }
            }
            Err(e) => {
                let msg = e.to_string();
                // 把錯誤訊息也推送到前端進度 log（使用者可即時看到詳情）
                let _ = window.emit("sync-progress", format!("[{}] 錯誤：{}", pt, msg));
                errors.push(msg.clone());
                pool_results.push(PoolSyncResult { pool_type: pt.clone(), inserted: -1, error: Some(msg.clone()) });
                // TOKEN_EXPIRED 時停止，其他錯誤繼續嘗試剩餘池子
                if msg.contains("TOKEN_EXPIRED") { break; }
            }
        }
    }

    Ok(SyncResult { total_inserted, pool_results, errors })
}

// ── 診斷 / 監聽 ───────────────────────────────────────────────────────────

#[tauri::command]
pub fn diagnose_log() -> logparser::LogDiagnostic {
    logparser::diagnose()
}

/// 等待 log 出現新 token 後立即回傳（最多等 120 秒）
#[tauri::command]
pub async fn wait_for_token(current_token: String) -> Result<DetectResult, String> {
    match logparser::poll_for_new_token(&current_token, 800, 120).await {
        Some(info) => Ok(DetectResult { token: info.token, server_id: info.server_id }),
        None => Err("等待逾時（120 秒內沒有偵測到新 token）。\n請確認已在遊戲中開啟「尋訪詳情」頁面。".into()),
    }
}

// ── 查詢 ──────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn get_pulls(uid: String, pool_type: Option<String>, db: State<'_, Db>) -> Result<Vec<Pull>, String> {
    db.get_pulls(&uid, pool_type.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_statistics(uid: String, db: State<'_, Db>) -> Result<std::collections::HashMap<String, statistics::PoolStats>, String> {
    let pulls = db.get_pulls(&uid, None).map_err(|e| e.to_string())?;
    Ok(statistics::analyze_all(&pulls))
}

#[tauri::command]
pub fn list_accounts(db: State<'_, Db>) -> Result<Vec<crate::db::Account>, String> {
    db.list_accounts().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_account(uid: String, db: State<'_, Db>) -> Result<(), String> {
    db.delete_account(&uid).map_err(|e| e.to_string())
}

// ── 匯出 ──────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn export_csv(uid: String, path: String, db: State<'_, Db>) -> Result<(), String> {
    use std::io::Write;
    let pulls = db.get_pulls(&uid, None).map_err(|e| e.to_string())?;
    let mut f = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    writeln!(f, "\u{FEFF}uid,server_id,pool_type,seq_id,char_id,char_name,rarity,gacha_ts,pool_id,pool_name")
        .map_err(|e| e.to_string())?;
    for p in &pulls {
        writeln!(f, "{},{},{},{},{},{},{},{},{},{}",
            p.uid, p.server_id, p.pool_type, p.seq_id, p.char_id,
            p.char_name, p.rarity, p.gacha_ts, p.pool_id, p.pool_name
        ).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn export_json(uid: String, path: String, db: State<'_, Db>) -> Result<(), String> {
    let pulls = db.get_pulls(&uid, None).map_err(|e| e.to_string())?;
    let clean: Vec<_> = pulls.iter().map(|p| serde_json::json!({
        "uid": p.uid, "pool_type": p.pool_type, "seq_id": p.seq_id,
        "char_id": p.char_id, "char_name": p.char_name, "rarity": p.rarity,
        "gacha_ts": p.gacha_ts, "pool_id": p.pool_id, "pool_name": p.pool_name,
    })).collect();
    let json = serde_json::to_string_pretty(&clean).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())?;
    Ok(())
}
