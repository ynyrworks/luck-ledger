//! HGWebview.log 解析器
//!
//! 終末地使用 Unity WebView (HGWebview)，不是 Chromium。
//! 玩家在遊戲內開啟「尋訪詳情」後，含 u8_token 的 URL 會寫入日誌檔。
//!
//! 日誌位置：%USERPROFILE%\AppData\LocalLow\Gryphline\Endfield\sdklogs\HGWebview.log
//!
//! 參考：
//!   - daydreamer-json/ak-endfield-gacha-link-gen
//!   - holstonline/endfield-gacha-url
//!   - bhaoo/endfield-gacha

use anyhow::{bail, Result};
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use urlencoding::decode as url_decode;

/// 從日誌中提取含 u8_token 的 URL
static WEBVIEW_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)https://ef-webview[\w.-]*\.(gryphline|hypergryph)\.com[^\s'"<>]*u8_token=[^\s'"<>&]+[^\s'"<>]*"#
    ).unwrap()
});

/// 從 URL 中提取 u8_token（或 token）參數值
static TOKEN_RE: LazyLock<Regex> = LazyLock::new(|| {
    // 同時支援 u8_token= 和 token=，優先 u8_token
    Regex::new(r#"[?&]u8_token=([^&\s'"<>]+)"#).unwrap()
});

/// 備用：當 URL 只有 token= 而沒有 u8_token= 時使用
static TOKEN_FALLBACK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"[?&](?:token)=([^&\s'"<>]+)"#).unwrap()
});

/// 從 URL 中提取 server 或 server_id 參數值
static SERVER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[?&]server(?:_id)?=(\d+)").unwrap()
});

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ExtractedInfo {
    pub token:     String,
    pub server_id: String,
    pub raw_url:   String,
}

/// 已知的日誌路徑
fn log_paths() -> Vec<PathBuf> {
    let user = std::env::var("USERPROFILE").unwrap_or_default();
    let local_low = PathBuf::from(&user).join("AppData").join("LocalLow");

    vec![
        // 國際服
        local_low.join("Gryphline").join("Endfield").join("sdklogs").join("HGWebview.log"),
        // 國際服（備用大小寫）
        local_low.join("gryphline").join("Endfield").join("sdklogs").join("HGWebview.log"),
        // 中國服（鷹角）
        local_low.join("Hypergryph").join("Endfield").join("sdklogs").join("HGWebview.log"),
        local_low.join("hypergryph").join("Endfield").join("sdklogs").join("HGWebview.log"),
    ]
}

/// 從日誌內容中解析出最新的 token 資訊
fn parse_log_content(content: &str) -> Option<ExtractedInfo> {
    // 收集所有符合的 URL，取最後一筆（最新）
    let mut last_match: Option<ExtractedInfo> = None;

    for m in WEBVIEW_URL_RE.find_iter(content) {
        let url = m.as_str();
        // 先找 u8_token=，找不到再試 token=
        let maybe_cap = TOKEN_RE.captures(url)
            .or_else(|| TOKEN_FALLBACK_RE.captures(url));

        if let Some(token_cap) = maybe_cap {
            let raw_token = &token_cap[1];
            // 日誌中的 token 已被 URL 編碼（含 %2F, %2B, %3D 等），
            // 必須解碼後再交給 api.rs，由那裡重新精確 encode 後送出。
            let token = url_decode(raw_token)
                .map(|s| s.into_owned())
                .unwrap_or_else(|_| raw_token.to_string());

            let server_id = SERVER_RE.captures(url)
                .map(|c| c[1].to_string())
                .unwrap_or_else(|| "3".to_string()); // 預設國際服

            last_match = Some(ExtractedInfo {
                token,
                server_id,
                raw_url: url.to_string(),
            });
        }
    }

    last_match
}

/// 從指定日誌檔案提取 token
pub fn extract_from_log(log_path: &Path) -> Result<ExtractedInfo> {
    if !log_path.is_file() {
        bail!("日誌檔不存在：{}", log_path.display());
    }

    let content = std::fs::read_to_string(log_path)
        .map_err(|e| anyhow::anyhow!("無法讀取日誌：{e}"))?;

    parse_log_content(&content)
        .ok_or_else(|| anyhow::anyhow!(
            "日誌中找不到含 u8_token 的 URL。\n\
             請確認已在遊戲內開啟「尋訪詳情」頁面。\n\n\
             注意：1.1 版本後此日誌可能不再記錄 URL，\n\
             若確認已開啟仍無法偵測，請改用手動貼上 Token。"
        ))
}

/// 自動掃描所有已知路徑，提取 token
pub fn auto_detect() -> Option<ExtractedInfo> {
    for path in log_paths() {
        if !path.is_file() { continue; }
        log::info!("掃描日誌：{}", path.display());
        if let Ok(info) = extract_from_log(&path) {
            log::info!("成功提取 token（server_id={}）", info.server_id);
            return Some(info);
        }
    }
    None
}

/// 掃描自訂路徑（可指向 sdklogs 目錄、Endfield 目錄、或直接指向 .log 檔）
pub fn scan_custom_path(path: &str) -> Option<ExtractedInfo> {
    let p = PathBuf::from(path);

    // 直接是 log 檔
    if p.is_file() && p.extension().is_some_and(|e| e == "log") {
        return extract_from_log(&p).ok();
    }

    // 嘗試各種子路徑
    let candidates = [
        p.join("HGWebview.log"),
        p.join("sdklogs").join("HGWebview.log"),
        p.join("Endfield").join("sdklogs").join("HGWebview.log"),
    ];

    for candidate in &candidates {
        if candidate.is_file() {
            if let Ok(info) = extract_from_log(candidate) {
                return Some(info);
            }
        }
    }

    // 遞迴找 HGWebview.log
    find_log_recursive(&p, 3)
        .and_then(|path| extract_from_log(&path).ok())
}

/// 遞迴搜尋 HGWebview.log（最多 depth 層）
fn find_log_recursive(dir: &Path, depth: u32) -> Option<PathBuf> {
    if depth == 0 || !dir.is_dir() { return None; }
    let target = dir.join("HGWebview.log");
    if target.is_file() { return Some(target); }

    let rd = std::fs::read_dir(dir).ok()?;
    for entry in rd.flatten() {
        if entry.file_type().ok()?.is_dir() {
            if let Some(found) = find_log_recursive(&entry.path(), depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

/// 列出所有已掃描的路徑（供前端顯示除錯）
pub fn list_known_log_paths() -> Vec<String> {
    log_paths()
        .into_iter()
        .map(|p| {
            let exists = p.is_file();
            format!("{} [{}]", p.display(), if exists { "存在" } else { "不存在" })
        })
        .collect()
}

// ── 診斷 ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize)]
pub struct LogDiagnostic {
    /// 找到的日誌路徑（或空白）
    pub log_path:       String,
    /// 日誌最後修改時間（或 N/A）
    pub log_mtime:      String,
    /// 日誌總行數
    pub total_lines:    usize,
    /// 含 ef-webview URL 的行數
    pub url_lines:      usize,
    /// 最後幾行含 ef-webview 的原始內容（已遮蓋 token）
    pub last_url_lines: Vec<String>,
    /// 成功解析出 token（server_id）
    pub detected:       Option<String>,
    /// 所有已掃描路徑狀態
    pub scanned_paths:  Vec<String>,
}

/// 遮蓋 token（只顯示前 12 字元）
fn mask_url(url: &str) -> String {
    // 遮蓋 u8_token= 或 token= 後面的值
    let re = regex::Regex::new(r"([?&](?:u8_token|token)=)([^&\s]{12})([^&\s]*)").unwrap();
    re.replace_all(url, |caps: &regex::Captures| {
        format!("{}{}...<masked>", &caps[1], &caps[2])
    }).into_owned()
}

/// 讀取日誌並回傳診斷資訊（不做任何修改）
pub fn diagnose() -> LogDiagnostic {
    let scanned_paths: Vec<String> = log_paths().iter().map(|p| {
        format!("{} [{}]", p.display(), if p.is_file() { "存在" } else { "不存在" })
    }).collect();

    // 找第一個存在的日誌檔
    let Some(log_path) = log_paths().into_iter().find(|p| p.is_file()) else {
        return LogDiagnostic {
            log_path: String::new(),
            log_mtime: "N/A".into(),
            total_lines: 0,
            url_lines: 0,
            last_url_lines: vec![],
            detected: None,
            scanned_paths,
        };
    };

    // 修改時間
    let mtime = std::fs::metadata(&log_path)
        .ok()
        .and_then(|m| m.modified().ok())
        .map(|t| {
            let dt: chrono::DateTime<chrono::Local> = t.into();
            dt.format("%Y-%m-%d %H:%M:%S").to_string()
        })
        .unwrap_or_else(|| "N/A".into());

    // 讀取內容
    let content = match std::fs::read_to_string(&log_path) {
        Ok(c) => c,
        Err(e) => {
            return LogDiagnostic {
                log_path: log_path.display().to_string(),
                log_mtime: mtime,
                total_lines: 0,
                url_lines: 0,
                last_url_lines: vec![format!("讀取失敗: {e}")],
                detected: None,
                scanned_paths,
            };
        }
    };

    let total_lines = content.lines().count();

    // 找含 ef-webview 的行（不限 regex，只要包含 ef-webview 就算）
    let url_lines_raw: Vec<&str> = content.lines()
        .filter(|l| l.to_lowercase().contains("ef-webview"))
        .collect();
    let url_lines = url_lines_raw.len();

    // 取最後 5 筆，遮蓋 token
    let last_url_lines: Vec<String> = url_lines_raw.iter().rev().take(5).rev()
        .map(|l| mask_url(l))
        .collect();

    let detected = parse_log_content(&content)
        .map(|info| format!("server_id={} token={}...", info.server_id, &info.token[..info.token.len().min(12)]));

    LogDiagnostic {
        log_path: log_path.display().to_string(),
        log_mtime: mtime,
        total_lines,
        url_lines,
        last_url_lines,
        detected,
        scanned_paths,
    }
}

/// 監聽模式：等待 log 檔出現**新增內容**並包含新的 token 後才回傳。
///
/// # 關鍵設計
/// - 啟動時先讀一次 log，把「現在已有的 token」記為基準（`baseline_token`）。
/// - **只有當 log 檔案大小增加**時才去解析新內容。
/// - 解析到的 token 必須與 `baseline_token` 不同才算「真正新的 token」。
/// - 不依賴前端傳入的 `_hint_token`，避免初始為空字串導致立刻誤判為「找到」。
pub async fn poll_for_new_token(
    _hint_token: &str,      // 保留參數兼容，但不直接使用
    interval_ms: u64,
    timeout_secs: u64,
) -> Option<ExtractedInfo> {
    use tokio::time::{sleep, Duration, Instant};

    // ── 步驟 1：以現在 log 中最新的 token 作為基準 ────────────────────────
    let baseline_token = auto_detect().map(|i| i.token).unwrap_or_default();
    log::info!("監聽基準 token（前12字）: {}...", &baseline_token[..baseline_token.len().min(12)]);

    // ── 步驟 2：記錄各個 log 檔案目前的大小 ─────────────────────────────
    let init_sizes: Vec<(std::path::PathBuf, u64)> = log_paths().into_iter().map(|p| {
        let sz = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        (p, sz)
    }).collect();

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);

    // ── 步驟 3：輪詢等待 log 出現新增內容 ────────────────────────────────
    loop {
        if Instant::now() >= deadline { break; }
        sleep(Duration::from_millis(interval_ms)).await;

        for (path, init_sz) in &init_sizes {
            if !path.is_file() { continue; }

            // 只有檔案大小增加才繼續（確保有新增內容）
            let current_sz = match std::fs::metadata(path) {
                Ok(m) => m.len(),
                Err(_) => continue,
            };
            if current_sz <= *init_sz { continue; }

            // 只讀並解析新增的部分
            let content = match std::fs::read_to_string(path) {
                Ok(c) => c,
                Err(_) => continue,
            };
            let byte_offset = *init_sz as usize;
            let safe_offset = (0..=byte_offset.min(content.len()))
                .rev()
                .find(|&i| content.is_char_boundary(i))
                .unwrap_or(0);
            let new_content = &content[safe_offset..];

            if let Some(info) = parse_log_content(new_content) {
                // 確認與基準不同才回傳（真正的新 token）
                if info.token != baseline_token {
                    log::info!("偵測到新 token（前12字）: {}...", &info.token[..info.token.len().min(12)]);
                    return Some(info);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_url_from_log() {
        let log = r#"
[2026-04-01 12:00:00] WebPortal url: https://ef-webview.gryphline.com/webview/char?server=2&lang=en-us&u8_token=abc123xyz789
[2026-04-01 12:01:00] Some other log line
[2026-04-01 12:05:00] WebPortal url: https://ef-webview.gryphline.com/webview/char?server=2&lang=en-us&u8_token=newer_token_456
        "#;
        let info = parse_log_content(log).unwrap();
        assert_eq!(info.token, "newer_token_456");
        assert_eq!(info.server_id, "2");
    }

    #[test]
    fn test_url_encoded_token() {
        let log = r#"
[2026-04-01 12:00:00] WebPortal url: https://ef-webview.gryphline.com/webview/char?server=3&lang=en-us&u8_token=abc%2F123%2Bxyz%3D%3D
        "#;
        let info = parse_log_content(log).unwrap();
        // 應自動 URL 解碼
        assert_eq!(info.token, "abc/123+xyz==");
        assert_eq!(info.server_id, "3");
    }

    #[test]
    fn test_no_match() {
        let log = "just some random log text without any URLs";
        assert!(parse_log_content(log).is_none());
    }
}
