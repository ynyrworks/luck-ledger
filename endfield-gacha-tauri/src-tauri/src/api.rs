//! Endfield Gacha API Client
//!
//! API 端點與參數基於社群工具確認：
//!   - 角色池：https://ef-webview.gryphline.com/api/record/char
//!   - 武器池：https://ef-webview.gryphline.com/api/record/weapon
//!   - 分頁：seq_id 遊標，每頁最多 5 筆，hasMore 判斷
//!   - 錯誤碼：40100 = token 過期
//!
//! 參考：
//!   - daydreamer-json/ak-endfield-gacha-link-gen
//!   - bhaoo/endfield-gacha

use anyhow::{bail, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use std::time::Duration;
use tokio::time::sleep;
use urlencoding::encode as url_encode;

// ── Pool type ─────────────────────────────────────────────────────────────

/// 角色池類型
pub const CHAR_POOL_TYPES: &[(&str, &str)] = &[
    ("character_special",  "E_CharacterGachaPoolType_Special"),   // 限定尋訪
    ("character_standard", "E_CharacterGachaPoolType_Standard"),  // 基礎尋訪
    ("character_beginner", "E_CharacterGachaPoolType_Beginner"),  // 啟程尋訪
];

pub fn all_pool_keys() -> Vec<String> {
    CHAR_POOL_TYPES.iter().map(|(k, _)| k.to_string()).collect()
}

fn pool_type_api_value(pool_key: &str) -> Option<&'static str> {
    CHAR_POOL_TYPES.iter().find(|(k, _)| *k == pool_key).map(|(_, v)| *v)
}

// ── 提供者 domain ─────────────────────────────────────────────────────────

fn api_domain(server_id: &str) -> &'static str {
    match server_id {
        // 中國服用 hypergryph
        "1" => "ef-webview.hypergryph.com",
        // 國際服用 gryphline
        _ => "ef-webview.gryphline.com",
    }
}

// ── API 回應結構 ───────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct ApiResponse {
    code: Option<i32>,
    #[serde(default)]
    msg:  String,
    data: Option<ApiData>,
}

#[derive(Debug, Deserialize)]
struct ApiData {
    #[serde(default)]
    list: Vec<RawRecord>,
    #[serde(alias = "hasMore", default)]
    has_more: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RawRecord {
    #[serde(alias = "seqId", alias = "seq_id", default)]
    pub seq_id:    String,

    /// 角色 ID
    #[serde(alias = "charId", alias = "char_id", default)]
    pub char_id:   String,

    /// 角色名稱
    #[serde(alias = "charName", alias = "char_name", default)]
    pub char_name: String,

    /// 稀有度（4/5/6）
    #[serde(default)]
    pub rarity:    u8,

    /// 是否新角色
    #[serde(alias = "isNew", alias = "is_new", default)]
    pub is_new:    bool,

    /// 是否免費（保底？）
    #[serde(alias = "isFree", alias = "is_free", default)]
    pub is_free:   bool,

    /// 抽卡時間（ISO 8601 或 timestamp）
    #[serde(alias = "gachaTs", alias = "gacha_ts", default)]
    pub gacha_ts:  String,

    /// 卡池 ID
    #[serde(alias = "poolId", alias = "pool_id", default)]
    pub pool_id:   String,

    /// 卡池名稱
    #[serde(alias = "poolName", alias = "pool_name", default)]
    pub pool_name: String,
}

// ── 錯誤碼 ────────────────────────────────────────────────────────────────

const CODE_TOKEN_EXPIRED: i32 = 40100;

// ── HTTP 客戶端（單例，禁代理保護 token）────────────────────────────────

static HTTP_CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(15))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        .build()
        .expect("Failed to build HTTP client")
});

const PAGES_PER_PAUSE: u32 = 5;
const PAUSE_MS: u64 = 500;
const RETRY_MAX: u32 = 5;

// ── 請求 ──────────────────────────────────────────────────────────────────

async fn request_once(
    server_id: &str,
    token:     &str,
    pool_key:  &str,
    seq_id:    Option<&str>,
    lang:      &str,
) -> Result<(Vec<RawRecord>, bool)> {
    let domain    = api_domain(server_id);
    let pool_type = pool_type_api_value(pool_key).unwrap_or(pool_key);

    // 手動建構 URL，對 token 進行精確的 percent-encoding，
    // 避免 reqwest .query() 對特殊字符（如 +）的編碼行為不一致。
    // token 在此已是 decoded 形式（由 logparser 解碼），需重新編碼。
    let encoded_token = url_encode(token);
    let encoded_pool  = url_encode(pool_type);

    let mut url_str = format!(
        "https://{domain}/api/record/char\
         ?server_id={server_id}\
         &token={encoded_token}\
         &pool_type={encoded_pool}\
         &lang={lang}"
    );
    if let Some(sid) = seq_id {
        url_str.push_str(&format!("&seq_id={sid}"));
    }

    log::debug!("API 請求: {}", &url_str[..url_str.find('?').unwrap_or(url_str.len())]);

    // 取得原始 response body，便於除錯
    let http_resp = HTTP_CLIENT.get(&url_str).send().await?;
    let status = http_resp.status();
    let body = http_resp.text().await
        .unwrap_or_else(|e| format!("(讀取 body 失敗: {e})"));

    if !status.is_success() {
        bail!("HTTP {status}：{body}");
    }

    let resp: ApiResponse = serde_json::from_str(&body)
        .map_err(|e| anyhow::anyhow!("JSON 解析失敗: {e}\n回應內容: {body}"))?;

    let code = resp.code.unwrap_or(0);
    log::debug!("API 回應 code={code} msg={}", resp.msg);

    if code == CODE_TOKEN_EXPIRED {
        bail!("TOKEN_EXPIRED：Token 已過期（code={code}），請重新在遊戲中開啟「尋訪詳情」頁面後再同步。");
    }
    if code != 0 {
        bail!("API 錯誤 code={code}：{}", resp.msg);
    }

    match resp.data {
        Some(data) => Ok((data.list, data.has_more)),
        None => Ok((vec![], false)),
    }
}

async fn request_with_retry(
    server_id: &str, token: &str, pool_key: &str,
    seq_id: Option<&str>, lang: &str,
) -> Result<(Vec<RawRecord>, bool)> {
    let mut delay = 0.3f64;
    for attempt in 1..=RETRY_MAX {
        match request_once(server_id, token, pool_key, seq_id, lang).await {
            Ok(result) => return Ok(result),
            Err(e) => {
                let msg = e.to_string();
                // token 過期不重試
                if msg.contains("TOKEN_EXPIRED") { return Err(e); }
                if attempt >= RETRY_MAX { return Err(e); }
                log::warn!("請求失敗（第{attempt}次），{delay:.1}s 後重試：{msg}");
                sleep(Duration::from_secs_f64(delay)).await;
                delay = (delay * 2.0).min(5.0);
            }
        }
    }
    unreachable!()
}

// ── 進度回呼 ──────────────────────────────────────────────────────────────

pub type NotifyFn = Box<dyn Fn(&str) + Send + Sync>;

// ── 抓取 ──────────────────────────────────────────────────────────────────

/// 全量抓取指定角色池
pub async fn fetch_all(
    server_id: &str,
    token:     &str,
    pool_key:  &str,
    lang:      &str,
    notify:    Option<&NotifyFn>,
) -> Result<Vec<RawRecord>> {
    let mut all = Vec::new();
    let mut seq_id: Option<String> = None;
    let mut page = 0u32;

    loop {
        page += 1;
        if page > 1 && (page - 1) % PAGES_PER_PAUSE == 0 {
            if let Some(n) = notify { n(&format!("[{pool_key}] 稍作暫停...")); }
            sleep(Duration::from_millis(PAUSE_MS)).await;
        }
        if let Some(n) = notify {
            n(&format!("[{pool_key}] 第 {page} 頁..."));
        }

        let (records, has_more) = request_with_retry(
            server_id, token, pool_key, seq_id.as_deref(), lang,
        ).await?;

        if records.is_empty() { break; }

        let last_seq = records.last().map(|r| r.seq_id.clone()).unwrap_or_default();
        all.extend(records);

        if !has_more || last_seq.is_empty() { break; }
        seq_id = Some(last_seq);
    }

    if let Some(n) = notify {
        n(&format!("[{pool_key}] 完成，共 {} 筆", all.len()));
    }
    Ok(all)
}

/// 增量抓取：只抓 seq_id > stop_seq_id 的紀錄
pub async fn fetch_incremental(
    server_id:   &str,
    token:       &str,
    pool_key:    &str,
    lang:        &str,
    stop_seq_id: &str,
    notify:      Option<&NotifyFn>,
) -> Result<Vec<RawRecord>> {
    let mut new_records = Vec::new();
    let mut seq_id: Option<String> = None;
    let mut page = 0u32;

    loop {
        page += 1;
        if page > 1 && (page - 1) % PAGES_PER_PAUSE == 0 {
            sleep(Duration::from_millis(PAUSE_MS)).await;
        }

        let (records, has_more) = request_with_retry(
            server_id, token, pool_key, seq_id.as_deref(), lang,
        ).await?;

        if records.is_empty() { break; }

        let mut should_stop = false;
        let last_seq = records.last().map(|r| r.seq_id.clone()).unwrap_or_default();

        for r in records {
            if !r.seq_id.is_empty() && r.seq_id.as_str() <= stop_seq_id {
                should_stop = true;
                break;
            }
            new_records.push(r);
        }

        if should_stop || !has_more || last_seq.is_empty() { break; }
        seq_id = Some(last_seq);
    }

    if let Some(n) = notify {
        n(&format!("[{pool_key}] 增量完成，新增 {} 筆", new_records.len()));
    }
    Ok(new_records)
}
