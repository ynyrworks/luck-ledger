//! 白銀之城：手動匯入（序號 CSV、Silver Palace Pity 備份、官方分頁 JSON）、
//! 分池授權直讀（循序限速、HTTP 429 指數退避與 Retry-After），以及一鍵本機取得。
//! 行為對齊 Go 版 import_silver.go / silver_pages.go / silver_direct.go / silver_oneclick.go。
//!
//! 安全：入口字串與 grant 只在記憶體，用完清零；錯誤與摘要只含固定文字、計數與安全欄位名。

use crate::db::{ImportResult, Store};
use crate::games::{game_of, pool_type_name, GAME_SILVER};
use crate::http::Sleeper;
use crate::record::ImportRow;
use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const SILVER_REGIONS: [(&str, &str); 4] = [("976", "asia"), ("977", "hmt"), ("978", "eu"), ("979", "na")];
pub const SILVER_POOL_IDS: [(&str, &str); 5] = [("2001", "limited"), ("1001", "standard"), ("3001", "motive"), ("1002", "smotive"), ("4001", "debut")];
pub const ERR_FORMAT: &str = "請貼上完整的 Beta 匯入字串，勿貼網址、登入資料或單獨的憑證";
const ERR_PAGE: &str = "官方回應格式不符，請確認紀錄頁版本";
const ERR_EXPIRED: &str = "官方未接受紀錄授權，請取得新的完整字串";

/// 直讀節流參數（與 Go 版相同）。
pub struct RateLimit {
    pub page_delay: Duration,
    pub pool_delay: Duration,
    pub max_retries_429: u32,
    pub backoff_base: Duration,
    pub backoff_max: Duration,
    pub max_retry_after: Duration,
}

pub const RATE_LIMIT: RateLimit = RateLimit {
    page_delay: Duration::from_millis(600),
    pool_delay: Duration::from_millis(1500),
    max_retries_429: 5,
    backoff_base: Duration::from_secs(1),
    backoff_max: Duration::from_secs(16),
    max_retry_after: Duration::from_secs(60),
};

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).unwrap())
}

fn pool_of_id(id: &str) -> Option<&'static str> {
    SILVER_POOL_IDS.iter().find(|(k, _)| *k == id).map(|(_, v)| *v)
}

fn is_silver_pool(pool: &str) -> bool {
    game_of(GAME_SILVER).and_then(|g| g.category(pool)).is_some()
}

fn featured(pool: &str) -> bool {
    game_of(GAME_SILVER).map(|g| g.featured_limit(pool) > 0).unwrap_or(false)
}

pub fn valid_uid(uid: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    re(&R, r"^[A-Za-z0-9_-]{1,40}$").is_match(uid)
}

/// 名稱也會匯出至試算表，排除公式、網址及控制字元。
pub fn valid_name(name: &str) -> bool {
    name.len() <= 240 && !name.contains(['\r', '\n', '\t', '\0', '=']) && !name.contains("://") && !name.starts_with(['+', '-', '@'])
}

// ───────────── 手動匯入 ─────────────

/// 序號,星級,名稱[,時間]；序號依各類卡池從舊到新編號。
pub fn parse_csv(pool: &str, data: &str) -> Result<Vec<ImportRow>, String> {
    if !is_silver_pool(pool) {
        return Err("請選擇卡池".into());
    }
    let mut rd = csv::ReaderBuilder::new().has_headers(false).flexible(true).from_reader(data.as_bytes());
    let mut rows = vec![];
    for (i, rec) in rd.records().enumerate() {
        let i = i + 1;
        let rec = rec.map_err(|_| format!("第 {i} 筆請填序號,星級,名稱，可再加時間"))?;
        if rec.len() < 3 || rec.len() > 4 {
            return Err(format!("第 {i} 筆請填序號,星級,名稱，可再加時間"));
        }
        let cols: Vec<String> = rec.iter().map(|c| c.trim().to_string()).collect();
        let id = cols[0].parse::<u64>().ok();
        let mut rank = cols[1].clone();
        let mut item_type = String::new();
        if featured(pool) {
            match rank.to_uppercase().as_str() {
                "5UP" => {
                    rank = "5".into();
                    item_type = "f".into();
                }
                "5歪" => {
                    rank = "5".into();
                    item_type = "o".into();
                }
                _ => {}
            }
        }
        let Some(id) = id.filter(|v| *v > 0) else { return Err(format!("第 {i} 筆請核對正整數序號、星級（3、4、5）及名稱")) };
        if !matches!(rank.as_str(), "3" | "4" | "5") || cols[2].is_empty() || !valid_name(&cols[2]) {
            return Err(format!("第 {i} 筆請核對正整數序號、星級（3、4、5）及名稱"));
        }
        let mut row = ImportRow { native_type: pool.into(), record_id: id.to_string(), rank: (rank.as_bytes()[0] - b'0') as i32, name: cols[2].clone(), item_type, ..Default::default() };
        if cols.len() == 4 && !cols[3].is_empty() {
            let nd = NaiveDateTime::parse_from_str(&cols[3], "%Y-%m-%d %H:%M:%S").map_err(|_| format!("第 {i} 筆時間格式應為 YYYY-MM-DD HH:MM:SS"))?;
            let t = chrono::Local.from_local_datetime(&nd).earliest().ok_or_else(|| format!("第 {i} 筆時間格式應為 YYYY-MM-DD HH:MM:SS"))?;
            row.time_ms = t.timestamp_millis();
            row.time_raw = row.time_ms.to_string();
        }
        rows.push(row);
    }
    Ok(rows)
}

#[derive(Deserialize)]
struct BackupEvent {
    #[serde(default, alias = "K")]
    k: String,
    #[serde(default, alias = "Item")]
    item: String,
    #[serde(default, alias = "C")]
    c: i64,
}

/// silverpalacepity.com 的 Export 備份：t 是按鈕時間不能當抽卡時間；n 未細分星級，以 tier 0 只計總數與間隔。
pub fn parse_backup(data: &str) -> Result<Vec<ImportRow>, String> {
    let pools: BTreeMap<String, Vec<BackupEvent>> = serde_json::from_str(data).map_err(|_| "無法解析 Silver Palace Pity 備份".to_string())?;
    let g = game_of(GAME_SILVER).unwrap();
    let mut rows = vec![];
    for (pool, events) in pools {
        let cat = g.category(&pool).ok_or("備份含未知卡池")?;
        let mut seq = 0;
        for (i, ev) in events.iter().enumerate() {
            let (rank, mut name) = (5, ev.item.trim().to_string());
            let rank = if ev.k == "n" && (ev.c == 1 || ev.c == 10) {
                name = "未記名".into();
                0
            } else if (ev.k == "f" || ev.k == "o") && ev.c == 1 && valid_name(&name) {
                if name.is_empty() {
                    name = "未記名".into();
                }
                rank
            } else {
                return Err(format!("{} 第 {} 筆備份格式錯誤", cat.name, i + 1));
            };
            if rows.len() as i64 + ev.c > 100_000 {
                return Err("備份超過十萬抽".into());
            }
            for _ in 0..ev.c {
                seq += 1;
                rows.push(ImportRow { native_type: pool.clone(), record_id: seq.to_string(), name: name.clone(), rank, item_type: ev.k.clone(), ..Default::default() });
            }
        }
    }
    Ok(rows)
}

// ───────────── 官方分頁 ─────────────

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SilverLog {
    pub name: String,
    pub pool: String,
    pub level: String,
    pub date: String,
    pub rarity: String,
    pub is_up: String,
    pub seq_id: String,
    pub raw_keys: String,
    pub non_object: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SilverPage {
    pub number: i64,
    pub code: Option<i64>,
    pub page: String,
    pub total: String,
    pub rows: Vec<SilverLog>,
}

/// 玩家貼上的官方回應（手動模式）：{number, code, data:{page,total_page,log_data:[{item_name,pool_type_name,level,date}]}}
pub fn pages_from_json(v: &Value) -> Result<Vec<SilverPage>, String> {
    let arr = v.as_array().ok_or("官方分頁格式錯誤")?;
    let mut out = vec![];
    for p in arr {
        let number = p["number"].as_i64().unwrap_or(0);
        let code = match &p["code"] {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        };
        let d = &p["data"];
        let rows = d["log_data"]
            .as_array()
            .map(|rs| {
                rs.iter()
                    .map(|r| SilverLog { name: r["item_name"].as_str().unwrap_or("").into(), pool: r["pool_type_name"].as_str().unwrap_or("").into(), level: scalar(&r["level"], true).unwrap_or_default(), date: scalar(&r["date"], true).unwrap_or_default(), ..Default::default() })
                    .collect()
            })
            .unwrap_or_default();
        out.push(SilverPage { number, code, page: scalar(&d["page"], true).unwrap_or_default(), total: scalar(&d["total_page"], true).unwrap_or_default(), rows });
    }
    Ok(out)
}

fn normalize_pool_label(s: &str) -> String {
    let mut out = s.trim().trim_start_matches('\u{FEFF}').to_string();
    for (a, b) in [("时", "時"), ("剧", "劇"), ("独", "獨"), ("驻", "駐"), ("启", "啟")] {
        out = out.replace(a, b);
    }
    out.replace("常駐", "固定")
}

/// 已知的中英文破幕類型名稱或官方卡池 ID → 內部卡池鍵；不認得回傳空字串。
pub fn pool_of_label(label: &str) -> &'static str {
    let norm = normalize_pool_label(label);
    if norm.is_empty() {
        return "";
    }
    if let Some(p) = pool_of_id(&norm) {
        return p;
    }
    match norm.as_str() {
        "限時劇目" | "限定劇目" | "限時角色" | "限定角色" => return "limited",
        "固定劇目" | "標準劇目" | "固定角色" => return "standard",
        "限時獨白" | "限定獨白" | "限時武器" | "限定武器" => return "motive",
        "固定獨白" | "標準獨白" | "固定武器" => return "smotive",
        "首演" | "首演劇目" | "首演破幕" | "破幕首演" | "新手劇目" | "新手破幕" | "初演" | "新手池" => return "debut",
        _ => {}
    }
    let clean = norm.replace(['-', '_'], " ").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    match clean.as_str() {
        "limited repertoire" | "limited time repertoire" | "limited character" | "character event" | "limited" => "limited",
        "standard repertoire" | "standard character" | "permanent repertoire" | "standard" => "standard",
        "limited monologue" | "limited time monologue" | "limited motive" | "limited time motive" | "limited weapon" | "motive" => "motive",
        "standard monologue" | "standard motive" | "permanent monologue" | "standard weapon" | "smotive" => "smotive",
        "debut" | "debut performance" | "debut repertoire" | "debut curtain" | "beginner repertoire" | "novice repertoire" | "a new curtain rises" => "debut",
        _ => "",
    }
}

fn pool_matches(pool: &str, label: &str) -> bool {
    is_silver_pool(pool) && pool_of_label(label) == pool
}

/// 直讀：授權已綁定卡池；空標籤採用授權卡池，只擋非法字元或明確屬於其他卡池的標籤。
fn pool_allowed_direct(pool: &str, label: &str) -> bool {
    if !is_silver_pool(pool) {
        return false;
    }
    let label = label.trim().trim_start_matches('\u{FEFF}');
    if label.is_empty() {
        return true;
    }
    if !valid_name(label) {
        return false;
    }
    let m = pool_of_label(label);
    m.is_empty() || m == pool
}

fn pad_time_part(tp: &str) -> String {
    let mut tp = tp.trim().to_string();
    let mut ampm = String::new();
    let up = tp.to_uppercase();
    if up.ends_with(" AM") || up.ends_with(" PM") {
        ampm = up[up.len() - 3..].to_string();
        tp = tp[..tp.len() - 3].trim().to_string();
    }
    let mut frac = String::new();
    if let Some(dot) = tp.find('.') {
        frac = tp[dot..].to_string();
        tp.truncate(dot);
    }
    let parts: Vec<String> = tp.split(':').map(|p| if p.len() == 1 && p.as_bytes()[0].is_ascii_digit() { format!("0{p}") } else { p.to_string() }).collect();
    if (2..=3).contains(&parts.len()) {
        tp = parts.join(":");
    }
    tp + &frac + &ampm
}

const DT: &str = "%Y-%m-%d %H:%M:%S";

fn year_ok(t: &NaiveDateTime) -> bool {
    use chrono::Datelike;
    (2020..=2100).contains(&t.year())
}

fn parse_unix(s: &str) -> Option<(i64, String)> {
    let t: NaiveDateTime = if s.contains('.') {
        let f: f64 = s.parse().ok()?;
        let sec = f as i64;
        let nsec = ((f - sec as f64) * 1e9) as u32;
        DateTime::<Utc>::from_timestamp(sec, nsec)?.naive_utc()
    } else {
        let n: i64 = s.parse().ok()?;
        match s.len() {
            10 => DateTime::<Utc>::from_timestamp(n, 0)?.naive_utc(),
            13 => DateTime::<Utc>::from_timestamp_millis(n)?.naive_utc(),
            16 => DateTime::<Utc>::from_timestamp_micros(n)?.naive_utc(),
            19 => DateTime::<Utc>::from_timestamp(n.div_euclid(1_000_000_000), n.rem_euclid(1_000_000_000) as u32)?.naive_utc(),
            _ => return None,
        }
    };
    if !year_ok(&t) {
        return None;
    }
    let stamp = if !s.contains('.') && (s.len() == 10 || s.len() == 13) { s.to_string() } else { t.format(DT).to_string() };
    Some((t.and_utc().timestamp_millis(), stamp))
}

/// 伺服器時間沒有時區：保留原始日期時間，相容斜線、句點、美歐月日年、中文字隔、ISO-8601 與 Unix 時間戳。
/// 回傳 (毫秒, 顯示用字串)。
pub fn parse_date(raw: &str) -> Option<(i64, String)> {
    let s = raw.trim_start_matches('\u{FEFF}').trim();
    if s.is_empty() {
        return None;
    }
    if s.len() == 14 {
        if let Ok(t) = NaiveDateTime::parse_from_str(s, "%Y%m%d%H%M%S") {
            if year_ok(&t) {
                return Some((t.and_utc().timestamp_millis(), t.format(DT).to_string()));
            }
        }
    }
    if (10..=22).contains(&s.len()) && s.as_bytes()[0].is_ascii_digit() && !s.contains(['-', '/', ':', ' ', 'T', '年', '月', '日']) {
        if let Some(v) = parse_unix(s) {
            return Some(v);
        }
    }
    // 帶時區：顯示用字串保留該時區的牆上時間，毫秒為實際時刻。
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Some((t.timestamp_millis(), t.naive_local().format(DT).to_string()));
    }
    for f in ["%Y-%m-%d %H:%M:%S %z", "%Y-%m-%d %H:%M:%S %:z", "%Y-%m-%d %H:%M:%S%:z", "%Y-%m-%d %H:%M:%S%.f %z", "%Y-%m-%d %H:%M:%S%.f %:z"] {
        if let Ok(t) = DateTime::parse_from_str(s, f) {
            return Some((t.timestamp_millis(), t.naive_local().format(DT).to_string()));
        }
    }
    for f in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M"] {
        if let Ok(t) = NaiveDateTime::parse_from_str(s, f) {
            return Some((t.and_utc().timestamp_millis(), t.format(DT).to_string()));
        }
    }
    static TZ: OnceLock<Regex> = OnceLock::new();
    let tz = re(&TZ, r"(?i)\s*(?:\((?:utc|gmt)?\s*[+-]?\d{1,2}(?::?\d{2})?\)|(?:utc|gmt)\s*[+-]?\d{1,2}(?::?\d{2})?|(?:utc|gmt)|[+-]\d{2}:?\d{2}|z)$");
    let mut clean = tz.replace(s, "").to_string();
    for (a, b) in [("年", "-"), ("月", "-"), ("日", " "), ("時", ":"), ("时", ":"), ("分", ":"), ("秒", "")] {
        clean = clean.replace(a, b);
    }
    let clean = clean.trim().trim_end_matches(':').split_whitespace().collect::<Vec<_>>().join(" ");
    let mut cands = vec![clean.clone()];
    let fix = |d: &str| d.replace(['/', '.'], "-");
    if let Some(idx) = clean.find([' ', 'T']).filter(|i| *i > 0) {
        cands.push(format!("{} {}", fix(&clean[..idx]), pad_time_part(&clean[idx + 1..])));
    } else {
        cands.push(fix(&clean));
    }
    const DATETIME: [&str; 27] = [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%d %I:%M:%S %p",
        "%Y-%m-%d %I:%M %p",
        "%m-%d-%Y %H:%M:%S",
        "%m-%d-%Y %H:%M",
        "%m-%d-%Y %I:%M:%S %p",
        "%m-%d-%Y %I:%M %p",
        "%d-%m-%Y %H:%M:%S",
        "%d-%m-%Y %H:%M",
        "%b %d, %Y %H:%M:%S",
        "%b %d, %Y %H:%M",
        "%b %d, %Y %I:%M:%S %p",
        "%b %d, %Y %I:%M %p",
        "%B %d, %Y %H:%M:%S",
        "%B %d, %Y %H:%M",
        "%d %b %Y %H:%M:%S",
        "%Y-%b-%d %H:%M:%S",
        // 以下為與 Go 版逐一對應時保留的同義格式（chrono 的數字欄位本就接受一或兩位）
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%m-%d-%Y %H:%M:%S",
        "%d-%m-%Y %H:%M:%S",
        "%b %d, %Y %H:%M:%S",
        "%Y-%m-%d %I:%M:%S %p",
        "%m-%d-%Y %I:%M:%S %p",
        "%Y-%m-%d %I:%M %p",
    ];
    const DATE: [&str; 3] = ["%Y-%m-%d", "%m-%d-%Y", "%d-%m-%Y"];
    for c in &cands {
        for f in DATETIME {
            if let Ok(t) = NaiveDateTime::parse_from_str(c, f) {
                if year_ok(&t) {
                    return Some((t.and_utc().timestamp_millis(), t.format(DT).to_string()));
                }
            }
        }
        for f in DATE {
            if let Ok(d) = NaiveDate::parse_from_str(c, f) {
                let t = d.and_hms_opt(0, 0, 0).unwrap();
                if year_ok(&t) {
                    return Some((t.and_utc().timestamp_millis(), t.format(DT).to_string()));
                }
            }
        }
    }
    None
}

/// 官方 level（0..4 或樣式名稱）或星級（rarity/star 3..5）→ (星級, 限定標記)。
pub fn parse_level(pool: &str, e: &SilverLog) -> Option<(i32, &'static str)> {
    let norm = |raw: &str| {
        let mut s = raw.trim_start_matches('\u{FEFF}').trim().to_lowercase();
        if let Some(head) = s.strip_suffix(".0") {
            if head.parse::<i64>().is_ok() {
                s = head.to_string();
            }
        }
        s
    };
    let is_up = matches!(e.is_up.trim().to_lowercase().as_str(), "1" | "true" | "yes" | "up");
    let feat = featured(pool);
    let lv = norm(&e.level);
    if !lv.is_empty() {
        return match lv.as_str() {
            "0" | "normal" | "blue" | "common" | "r" => Some((3, "")),
            "1" | "purple" | "sr" | "epic" | "2" | "purple_up" | "purple-up" | "purpleup" => Some((4, "")),
            "3" | "yellow" | "gold" | "orange" | "ssr" | "legendary" => Some((5, if feat && is_up { "f" } else { "" })),
            "4" | "yellow_up" | "yellow-up" | "yellowup" | "gold_up" | "gold-up" | "ssr_up" => Some((5, if feat { "f" } else { "" })),
            _ => None,
        };
    }
    let mut rar = norm(&e.rarity);
    if !rar.is_empty() {
        for p in ["★", "*", "星", "-star", "_star", "stars", "star"] {
            rar = rar.replace(p, "");
        }
        return match rar.trim() {
            "3" => Some((3, "")),
            "4" => Some((4, "")),
            "5" => Some((5, if feat && is_up { "f" } else { "" })),
            _ => None,
        };
    }
    None
}

fn diag_err(loc: &str, msg: &str, keys: &str, include: bool) -> String {
    if !include || keys.is_empty() {
        format!("{loc}{msg}")
    } else {
        format!("{loc}{msg}（欄位：{keys}）")
    }
}

/// 第 1 頁最新。嚴格模式（手動貼上）先驗證同一次完整快照；直讀模式保留已讀到的每一頁。
pub fn parse_pages(pool: &str, pages: &[SilverPage], strict: bool) -> Result<Vec<ImportRow>, String> {
    if pages.is_empty() {
        return Err("請加入官方紀錄頁".into());
    }
    let ordered: Vec<Option<&Vec<SilverLog>>> = if strict {
        let total: i64 = pages[0].total.parse().ok().filter(|t| (1..=20000).contains(t)).ok_or("官方總頁數無效或沒有紀錄")?;
        let mut ord: Vec<Option<&Vec<SilverLog>>> = vec![None; total as usize];
        for p in pages {
            let n = p.number;
            if p.code != Some(0) {
                return Err(format!("第 {n} 頁不是成功的官方回應"));
            }
            if n < 1 || n > total || (!p.page.is_empty() && p.page != n.to_string()) {
                return Err(format!("第 {n} 頁頁碼不符，請核對畫面"));
            }
            if ord[(n - 1) as usize].is_some() {
                return Err(format!("第 {n} 頁重複"));
            }
            if p.total != total.to_string() {
                return Err(format!("第 {n} 頁總頁數不一致，請重新取得同一批紀錄"));
            }
            if p.rows.is_empty() {
                return Err(format!("第 {n} 頁沒有 log_data 紀錄"));
            }
            ord[(n - 1) as usize] = Some(&p.rows);
        }
        ord
    } else {
        let mut ord = vec![];
        for p in pages {
            if p.code != Some(0) {
                return Err(format!("第 {} 頁不是成功的官方回應", p.number));
            }
            if !p.rows.is_empty() {
                ord.push(Some(&p.rows));
            }
        }
        if ord.is_empty() {
            return Ok(vec![]);
        }
        ord
    };
    let total = ordered.len();
    let mut rows = vec![];
    let mut seqs = vec![];
    let mut previous: Option<i64> = None;
    for (i, page) in ordered.iter().enumerate() {
        let Some(page) = page else { return Err(format!("缺少第 {} 頁（共 {total} 頁）", i + 1)) };
        if strict && i > 0 && Some(*page) == ordered[i - 1] {
            return Err(format!("第 {} 與 {} 頁內容完全相同，請核對是否重複貼上", i, i + 1));
        }
        for (j, e) in page.iter().enumerate() {
            let loc = format!("第 {} 頁第 {} 筆", i + 1, j + 1);
            if e.non_object {
                return Err(diag_err(&loc, "格式不是 JSON 物件", &e.raw_keys, !strict));
            }
            let ok = if strict { pool_matches(pool, &e.pool) } else { pool_allowed_direct(pool, &e.pool) };
            if !ok {
                return Err(diag_err(&loc, "的破幕類型不明或與所選卡池不符", &e.raw_keys, !strict));
            }
            let name = e.name.trim_start_matches('\u{FEFF}').trim();
            if name.is_empty() || !valid_name(name) {
                return Err(diag_err(&loc, "名稱無效", &e.raw_keys, !strict));
            }
            let Some((rank, kind)) = parse_level(pool, e) else { return Err(diag_err(&loc, "的 level 不明", &e.raw_keys, !strict)) };
            let Some((ms, stamp)) = parse_date(&e.date) else { return Err(diag_err(&loc, "日期須為 YYYY-MM-DD HH:MM:SS", &e.raw_keys, !strict)) };
            if strict {
                if let Some(p) = previous {
                    if ms > p {
                        return Err(format!("{loc}時間順序不符，請由最新頁開始編號"));
                    }
                }
            }
            previous = Some(ms);
            rows.push(ImportRow { native_type: pool.into(), rank, name: name.into(), time_raw: stamp, time_ms: ms, item_type: kind.into(), ..Default::default() });
            seqs.push(e.seq_id.trim().to_string());
        }
    }
    rows.reverse();
    seqs.reverse();
    let native = !strict && use_native_seqs(&seqs);
    for (i, r) in rows.iter_mut().enumerate() {
        r.record_id = if native { seqs[i].clone() } else { (i + 1).to_string() };
    }
    Ok(rows)
}

/// 全部紀錄皆為嚴格遞增的正整數序號時才採用原生序號。
fn use_native_seqs(seqs: &[String]) -> bool {
    if seqs.is_empty() {
        return false;
    }
    let mut prev = 0u64;
    for (i, s) in seqs.iter().enumerate() {
        if s.is_empty() || s.len() > 20 {
            return false;
        }
        let Ok(v) = s.parse::<u64>() else { return false };
        if v == 0 || (i > 0 && v <= prev) {
            return false;
        }
        prev = v;
    }
    true
}

/// 手動匯入入口（CSV、備份或官方分頁三擇一）。
pub fn import_manual(store: &Store, uid: &str, pool: &str, text: &str, pages: Option<&Value>) -> Result<ImportResult, String> {
    import_manual_at(store, uid, pool, text, pages, chrono::Utc::now().timestamp_millis())
}

/// 同 import_manual，指定「現在」（判斷官方分頁的最早一筆是否仍在安全天數內；測試用固定值）。
pub fn import_manual_at(store: &Store, uid: &str, pool: &str, text: &str, pages: Option<&Value>, now_ms: i64) -> Result<ImportResult, String> {
    let uid = uid.trim();
    if !valid_uid(uid) {
        return Err("請輸入 UID 或本機代號（1 至 40 個英數字、底線或連字號）".into());
    }
    let data = text.trim_start_matches('\u{FEFF}').trim();
    let (mut rows, source) = if let Some(pv) = pages {
        if !data.is_empty() {
            return Err("請分開匯入官方分頁與其他紀錄".into());
        }
        (parse_pages(pool, &pages_from_json(pv)?, true)?, "silver-pages")
    } else if data.starts_with('{') {
        (parse_backup(data)?, "silver-palace-pity")
    } else {
        (parse_csv(pool, data)?, "silver-manual")
    };
    if rows.is_empty() {
        return Err("沒有抽卡紀錄".into());
    }
    for r in rows.iter_mut() {
        r.game = GAME_SILVER.into();
        r.uid = uid.into();
        r.count = 1;
    }
    let mut res = ImportResult::default();
    store.import_rows(&rows, source, &mut res)?;
    if source == "silver-pages" {
        // 逐頁匯入一定要每一頁都到齊（parse_pages 嚴格模式），等於完整讀到最後一頁
        let _ = store.mark_silver_start(uid, pool, &rows[0].record_id, rows[0].time_ms, now_ms);
    }
    let added = *res.added.get(GAME_SILVER).unwrap_or(&0);
    res.skipped.insert(GAME_SILVER.into(), rows.len() as i64 - added);
    Ok(res)
}

// ───────────── 直讀 ─────────────

pub struct Access {
    pub uid: String,
    pub region: &'static str,
    pub pools: Vec<(&'static str, String)>,
}

impl Drop for Access {
    fn drop(&mut self) {
        for (_, v) in self.pools.iter_mut() {
            zeroize(v);
        }
    }
}

pub fn zeroize(s: &mut String) {
    silver_oneclick::mask::zeroize_string(s);
}

pub fn parse_access(input: &str, selected: &str) -> Result<Access, String> {
    static ROLE: OnceLock<Regex> = OnceLock::new();
    static GRANT: OnceLock<Regex> = OnceLock::new();
    let t = input.trim_start_matches('\u{FEFF}').trim();
    let fields: Vec<&str> = t.split('|').collect();
    if fields.len() < 3 || fields.len() > 7 || !re(&ROLE, r"^[0-9]{1,20}$").is_match(fields[0]) {
        return Err(ERR_FORMAT.into());
    }
    let region = SILVER_REGIONS.iter().find(|(k, _)| *k == fields[1]).map(|(_, v)| *v).ok_or("不支援這個伺服器，未送出請求")?;
    let mut a = Access { uid: format!("SP-{}-{}", fields[1], fields[0]), region, pools: vec![] };
    let mut seen = HashSet::new();
    for f in &fields[2..] {
        let Some((id, value)) = f.split_once(':') else { return Err(ERR_FORMAT.into()) };
        let Some(pool) = pool_of_id(id) else { return Err(ERR_FORMAT.into()) };
        if !seen.insert(pool) || value.len() > 8192 || !re(&GRANT, r"^[a-zA-Z0-9._~+/=%-]+$").is_match(value) {
            return Err(ERR_FORMAT.into());
        }
        if selected.is_empty() || pool == selected {
            a.pools.push((pool, value.to_string()));
        }
    }
    if a.pools.is_empty() {
        return Err("匯入字串未包含所選卡池".into());
    }
    Ok(a)
}

/// Retry-After：非負整數秒或 HTTP-date，限制在上限內。
pub fn parse_retry_after(h: &str, now: DateTime<Utc>, max: Duration) -> Option<Duration> {
    let s = h.trim();
    if s.is_empty() {
        return None;
    }
    let d = if let Ok(secs) = s.parse::<i64>() {
        if secs < 0 {
            return None;
        }
        Duration::from_secs(secs as u64)
    } else if let Ok(t) = DateTime::parse_from_rfc2822(s) {
        (t.with_timezone(&Utc) - now).to_std().unwrap_or(Duration::ZERO)
    } else {
        return None;
    };
    Some(if !max.is_zero() && d > max { max } else { d })
}

/// 第 attempt 次（1 起算）429 重試前的等待；優先尊重正值的 Retry-After。
pub fn backoff_429(attempt: u32, retry_after: &str, now: DateTime<Utc>) -> Duration {
    let rl = &RATE_LIMIT;
    if let Some(ra) = parse_retry_after(retry_after, now, rl.max_retry_after).filter(|d| !d.is_zero()) {
        return ra;
    }
    let mut d = rl.backoff_base;
    for _ in 1..attempt.max(1) {
        if d >= rl.backoff_max {
            return rl.backoff_max;
        }
        d *= 2;
    }
    d.min(rl.backoff_max)
}

fn scalar(v: &Value, trim: bool) -> Option<String> {
    let s = match v {
        Value::String(s) => {
            let s = s.trim_start_matches('\u{FEFF}');
            if trim {
                s.trim().to_string()
            } else {
                s.to_string()
            }
        }
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    Some(s)
}

fn pick<'a>(obj: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            return Some(v);
        }
        let lk = k.to_lowercase();
        if let Some((_, v)) = obj.iter().find(|(ok, _)| ok.to_lowercase() == lk) {
            return Some(v);
        }
    }
    None
}

fn pick_scalar(obj: &Map<String, Value>, trim: bool, keys: &[&str]) -> String {
    for k in keys {
        if let Some(s) = obj.get(*k).and_then(|v| scalar(v, trim)).filter(|s| !s.is_empty()) {
            return s;
        }
        let lk = k.to_lowercase();
        if let Some(s) = obj.iter().find(|(ok, _)| ok.to_lowercase() == lk).and_then(|(_, v)| scalar(v, trim)).filter(|s| !s.is_empty()) {
            return s;
        }
    }
    String::new()
}

/// 只回傳排序後的欄位名稱（值一律遮蔽）；異常或含機敏字串的鍵名以 <redacted> 取代。
pub fn safe_json_keys(obj: &Map<String, Value>, secret: &str) -> String {
    static KEY: OnceLock<Regex> = OnceLock::new();
    static DIG: OnceLock<Regex> = OnceLock::new();
    if obj.is_empty() {
        return "keys=[]".into();
    }
    let mut keys: Vec<&String> = obj.keys().collect();
    keys.sort();
    let truncated = keys.len() > 24;
    keys.truncate(24);
    let mut out: Vec<String> = keys
        .into_iter()
        .map(|k| {
            let l = k.to_lowercase();
            if !re(&KEY, r"^[A-Za-z0-9_.-]{1,48}$").is_match(k) || re(&DIG, r"^[0-9]{9,}$").is_match(k) || l.contains("bearer") || l.contains("http") || (!secret.is_empty() && k.contains(secret)) {
                "<redacted>".into()
            } else {
                k.clone()
            }
        })
        .collect();
    out.sort();
    if truncated {
        out.push("...".into());
    }
    format!("keys=[{}]", out.join(", "))
}

pub fn decode_raw_row(raw: &Value, secret: &str) -> Result<SilverLog, String> {
    let text = raw.to_string();
    if (!secret.is_empty() && text.contains(secret)) || text.contains("Bearer ") {
        return Err(ERR_PAGE.into());
    }
    let Some(obj) = raw.as_object() else { return Ok(SilverLog { non_object: true, raw_keys: "keys=[<non-object>]".into(), ..Default::default() }) };
    let mut row = SilverLog {
        name: pick_scalar(obj, true, &["item_name", "itemName", "name", "char_name", "charName", "character_name", "weapon_name", "weaponName", "motive_name", "motiveName", "reward_name", "goods_name", "card_name", "title"]),
        pool: pick_scalar(obj, true, &["pool_type_name", "poolTypeName", "pool_name", "poolName", "gacha_type_name", "gachaTypeName", "gacha_name", "gachaName", "banner_name", "bannerName", "pool_type", "poolType", "pool_id", "poolId", "gacha_type", "gachaType"]),
        level: pick_scalar(obj, true, &["level", "level_type", "levelType", "item_level", "itemLevel", "quality_level", "color"]),
        rarity: pick_scalar(obj, true, &["rarity", "rank", "rank_type", "rankType", "star", "stars", "grade", "quality"]),
        is_up: pick_scalar(obj, true, &["is_up", "isUp", "up", "is_featured", "isFeatured", "featured"]),
        date: pick_scalar(obj, true, &["date", "time", "gacha_time", "gachaTime", "create_time", "createTime", "created_at", "createdAt", "draw_time", "drawTime", "pull_time", "pullTime", "obtain_time", "obtainTime", "timestamp", "ts", "gacha_ts", "gachaTs", "datetime", "log_time", "logTime"]),
        seq_id: pick_scalar(obj, true, &["seq_id", "seqId", "log_id", "logId", "record_id", "recordId", "pull_id", "pullId", "id"]),
        raw_keys: safe_json_keys(obj, secret),
        non_object: false,
    };
    if row.name.is_empty() || (row.level.is_empty() && row.rarity.is_empty()) {
        if let Some(nested) = pick(obj, &["item", "reward", "goods"]).and_then(|v| v.as_object()).filter(|m| !m.is_empty()) {
            if row.name.is_empty() {
                row.name = pick_scalar(nested, true, &["item_name", "itemName", "name", "title"]);
            }
            if row.level.is_empty() {
                row.level = pick_scalar(nested, true, &["level", "level_type", "levelType"]);
            }
            if row.rarity.is_empty() {
                row.rarity = pick_scalar(nested, true, &["rarity", "rank", "star", "stars", "grade", "quality"]);
            }
        }
    }
    Ok(row)
}

fn extract_rows(obj: &Map<String, Value>) -> Option<Vec<Value>> {
    let mut found_empty = false;
    for k in ["log_data", "list", "records", "items", "rows", "gacha_log", "data"] {
        let Some(v) = pick(obj, &[k]) else { continue };
        match v {
            Value::Null => found_empty = true,
            Value::Array(a) if !a.is_empty() => return Some(a.clone()),
            Value::Array(_) => found_empty = true,
            _ => {}
        }
    }
    found_empty.then(Vec::new)
}

/// 診斷只含固定名稱、計數、HTTP 狀態、安全欄位名與篩選過的錯誤。
#[derive(Default)]
pub struct Progress {
    pub http: u16,
    pub pages: i64,
    pub total: i64,
    pub received: i64,
    pub parsed: i64,
    pub added: i64,
    pub duplicates: i64,
    pub retries: i64,
    pub note: String,
}

impl Progress {
    fn summary(&self, pool: &str, reason: &str) -> String {
        let status = if self.http > 0 { format!("HTTP {}", self.http) } else { "未取得 HTTP 回應".into() };
        let mut pages = self.pages.to_string();
        if self.total > 0 {
            pages += &format!("/{}", self.total);
        }
        format!("{pool}（{status}）讀取 {pages} 頁，收到 {} 筆，解析 {} 筆，新增 {} 筆，重複 {} 筆。{reason}", self.received, self.parsed, self.added, self.duplicates)
    }
}

pub struct DirectEnv<'a> {
    pub client: reqwest::blocking::Client,
    pub sleeper: &'a dyn Sleeper,
    /// 測試用：以 {region} 代換區域，例如 http://127.0.0.1:1234/{region}
    pub base: Option<String>,
    pub now: &'a dyn Fn() -> DateTime<Utc>,
    pub deadline: Instant,
}

impl DirectEnv<'_> {
    fn sleep(&self, d: Duration) -> bool {
        Instant::now() < self.deadline && self.sleeper.sleep(d)
    }
}

pub fn direct_client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .no_gzip()
        .build()
        .expect("建立 HTTP 用戶端失敗")
}

enum Once {
    Page(SilverPage, String),
    TooMany(String),
}

fn fetch_once(env: &DirectEnv, region: &str, grant: &str, n: i64, cursor: &str, pr: &mut Progress) -> Result<Once, String> {
    let base = match &env.base {
        Some(b) => b.replace("{region}", region),
        None => format!("https://pd-release-{region}-gacha.silverpalacegame.com"),
    };
    let q = url::form_urlencoded::Serializer::new(String::new()).append_pair("cursor", cursor).append_pair("page", &n.to_string()).append_pair("t", &(env.now)().timestamp_millis().to_string()).finish();
    let full = format!("{base}/server/index.php/gacha/get_list?{q}");
    let resp = env.client.get(&full).header("Authorization", format!("Bearer {grant}")).send().map_err(|_| "無法連線官方紀錄服務或已逾時".to_string())?;
    pr.http = resp.status().as_u16();
    match pr.http {
        200 => {}
        401 | 403 => return Err(ERR_EXPIRED.into()),
        429 => {
            let ra = resp.headers().get("Retry-After").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            return Ok(Once::TooMany(ra));
        }
        s => return Err(format!("官方服務回應 HTTP {s}，已停止")),
    }
    const LIMIT: usize = 2 << 20;
    let mut body = resp.bytes().map_err(|_| ERR_PAGE.to_string())?.to_vec();
    let result = parse_page_body(&body, n, grant, LIMIT);
    body.iter_mut().for_each(|b| *b = 0);
    result.map(|(p, next)| Once::Page(p, next))
}

fn parse_page_body(body: &[u8], n: i64, grant: &str, limit: usize) -> Result<(SilverPage, String), String> {
    if body.len() > limit {
        return Err(ERR_PAGE.into());
    }
    let b = body.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(body);
    let env: Value = serde_json::from_slice(b).map_err(|_| format!("{ERR_PAGE}（非有效 JSON）"))?;
    let Some(env) = env.as_object() else { return Err(format!("{ERR_PAGE}（非有效 JSON）")) };
    let mut code = env.get("code").and_then(|v| scalar(v, true)).unwrap_or_default();
    if code.is_empty() {
        code = env.get("retcode").and_then(|v| scalar(v, true)).unwrap_or_default();
    }
    if code.is_empty() {
        return Err(format!("{ERR_PAGE}（缺少 code 欄位）"));
    }
    if code != "0" {
        static NUM: OnceLock<Regex> = OnceLock::new();
        if matches!(code.as_str(), "401" | "403" | "-7399") {
            return Err(format!("{ERR_EXPIRED}（代碼 {code}）"));
        }
        if re(&NUM, r"^-?[0-9]{1,10}$").is_match(&code) {
            return Err(format!("官方回傳非成功代碼（代碼 {code}），請確認分池授權是否仍有效"));
        }
        return Err("官方回傳非成功代碼，請確認分池授權是否仍有效".into());
    }
    let mut page = SilverPage { number: n, code: Some(0), ..Default::default() };
    let data = env.get("data").cloned().unwrap_or(Value::Null);
    let empty = match &data {
        Value::Null => true,
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    };
    if empty {
        page.total = "0".into();
        return Ok((page, String::new()));
    }
    let (mut next, raw_rows) = match &data {
        Value::Array(a) => {
            page.total = "1".into();
            (String::new(), a.clone())
        }
        Value::Object(o) => {
            page.page = pick_scalar(o, true, &["page", "current_page", "cur_page", "page_num", "pageNum"]);
            page.total = pick_scalar(o, true, &["total_page", "totalPage", "total_pages", "totalPages", "page_total", "pages", "page_count"]);
            let next = pick_scalar(o, false, &["next_cursor", "nextCursor", "cursor", "next"]);
            let rows = match extract_rows(o) {
                Some(r) => r,
                None if page.total.is_empty() || page.total == "0" => vec![],
                None => return Err(format!("{ERR_PAGE}（缺少 log_data 或 list，data 欄位：{}）", safe_json_keys(o, grant))),
            };
            (next, rows)
        }
        _ => return Err(format!("{ERR_PAGE}（data 結構不符）")),
    };
    if next.len() > 4096 {
        return Err(ERR_PAGE.into());
    }
    for r in &raw_rows {
        page.rows.push(decode_raw_row(r, grant)?);
    }
    if next.contains(grant) && !grant.is_empty() {
        next.clear();
    }
    Ok((page, next))
}

fn fetch_page(env: &DirectEnv, region: &str, grant: &str, n: i64, cursor: &str, pr: &mut Progress) -> Result<(SilverPage, String), String> {
    let mut attempt = 0u32;
    loop {
        match fetch_once(env, region, grant, n, cursor, pr)? {
            Once::Page(p, next) => return Ok((p, next)),
            Once::TooMany(ra) => {
                if attempt >= RATE_LIMIT.max_retries_429 {
                    return Err(format!("官方限制查詢頻率（HTTP 429，已自動重試 {} 次仍受限），請稍後重試此池", RATE_LIMIT.max_retries_429));
                }
                attempt += 1;
                pr.retries += 1;
                if !env.sleep(backoff_429(attempt, &ra, (env.now)())) {
                    return Err("查詢中止".into());
                }
            }
        }
    }
}

/// 讀一個卡池的全部紀錄。回傳 (紀錄, 有沒有完整讀到最後一頁)：總頁數明確而且每頁都讀到，
/// 或官方沒給總頁數但最後一頁沒有下一頁游標，才算完整；遇到空頁、重複頁、游標重複而提早停止都不算。
fn read_pool(env: &DirectEnv, region: &str, pool: &str, grant: &str, pr: &mut Progress) -> Result<(Vec<ImportRow>, bool), String> {
    let mut pages: Vec<SilverPage> = vec![];
    let mut complete = false;
    let (mut total, mut count) = (1i64, 0usize);
    let mut seen = HashSet::new();
    let mut cursor = String::new();
    let mut n = 1i64;
    while n <= total {
        if n > 1 && !env.sleep(RATE_LIMIT.page_delay) {
            return Err("查詢中止".into());
        }
        pr.http = 0;
        let (mut p, next) = fetch_page(env, region, grant, n, &cursor, pr).map_err(|e| format!("第 {n} 頁：{e}"))?;
        pr.pages += 1;
        pr.received += p.rows.len() as i64;
        if n == 1 {
            if p.rows.is_empty() {
                if p.total == "1" {
                    pr.total = 1;
                }
                return Ok((vec![], false));
            }
            if p.total.is_empty() || p.total == "0" {
                if !next.is_empty() {
                    total = 20000;
                } else {
                    total = 1;
                    pr.total = 1;
                }
            } else {
                total = p.total.parse().ok().filter(|t| (1..=20000).contains(t)).ok_or_else(|| format!("第 1 頁：{ERR_PAGE}（total_page 無效）"))?;
                pr.total = total;
            }
        } else {
            // 官方前端只在第 1 頁讀 total_page；後續頁省略或浮動皆以第 1 頁為準。
            p.total = total.to_string();
            if p.rows.is_empty() {
                pr.note = format!("第 {n} 頁無更多資料，已保留先前紀錄。");
                break;
            }
            if pages.last().map(|l| l.rows == p.rows).unwrap_or(false) {
                pr.received -= p.rows.len() as i64;
                pr.note = format!("第 {n} 頁與前頁相同，已停止翻頁並保留先前紀錄。");
                break;
            }
        }
        count += p.rows.len();
        if count > 100_000 {
            return Err("單池資料量超出上限".into());
        }
        for r in &p.rows {
            if r.name.len() > 240 || r.pool.len() > 240 || r.date.len() > 64 || r.level.len() > 32 || r.rarity.len() > 32 || r.seq_id.len() > 64 {
                return Err(format!("{ERR_PAGE}（欄位長度異常，欄位：{}）", r.raw_keys));
            }
        }
        pages.push(p);
        if n < total {
            if next.is_empty() {
                if pr.total == 0 {
                    // 沒有總頁數：最後一頁沒有下一頁游標，讀完了
                    complete = true;
                    break;
                }
                cursor.clear();
                n += 1;
                continue;
            }
            if !seen.insert(next.clone()) {
                if pr.total > 0 && n < pr.total {
                    pr.note = format!("第 {n} 頁游標重複，已停止翻頁並保留已讀紀錄。");
                }
                break;
            }
            cursor = next;
        }
        n += 1;
        if n > total && pr.total > 0 {
            // 總頁數明確，每一頁都讀到了
            complete = true;
        }
    }
    Ok((parse_pages(pool, &pages, false)?, complete))
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct DirectResult {
    pub added: BTreeMap<String, i64>,
    pub skipped: BTreeMap<String, i64>,
    pub uid: String,
    pub counts: BTreeMap<String, i64>,
    pub details: Vec<String>,
    pub failures: i64,
    pub succeeded_pools: Vec<String>,
    pub failed_pools: Vec<String>,
}

/// 以記憶體中的完整字串直讀（貼上或一鍵取得共用）。input 用完即清零。
pub fn read_input(store: &Store, env: &DirectEnv, mut input: String, selected_pool: &str, stage: &dyn Fn(&str)) -> Result<DirectResult, String> {
    let parsed = parse_access(&input, selected_pool);
    zeroize(&mut input);
    let mut a = parsed.map_err(|e| format!("{e}。未連線，新增 0 筆"))?;
    let mut res = DirectResult { uid: a.uid.clone(), ..Default::default() };
    let n_pools = a.pools.len();
    for idx in 0..n_pools {
        let pool = a.pools[idx].0;
        let name = pool_type_name(GAME_SILVER, pool);
        if idx > 0 && !env.sleep(RATE_LIMIT.pool_delay) {
            res.failures += 1;
            res.failed_pools.push(name.clone());
            res.details.push(Progress::default().summary(&name, "查詢已取消或逾時，此池未寫入。"));
            break;
        }
        stage(&format!("讀取 {name}…"));
        let mut pr = Progress::default();
        let mut out = read_pool(env, a.region, pool, &a.pools[idx].1, &mut pr);
        zeroize(&mut a.pools[idx].1);
        if out.is_ok() && Instant::now() >= env.deadline {
            out = Err("查詢已取消或逾時".into());
        }
        let mut part_len = 0;
        let out = out.and_then(|(mut part, complete)| {
            part_len = part.len() as i64;
            if part.is_empty() {
                return Ok(());
            }
            pr.parsed = part_len;
            for r in part.iter_mut() {
                r.game = GAME_SILVER.into();
                r.uid = a.uid.clone();
                r.count = 1;
            }
            let mut single = ImportResult::default();
            match store.import_rows(&part, "silver-direct", &mut single) {
                Ok(()) => {
                    if complete {
                        // 完整讀到最後一頁：記下「紀錄從第一抽開始」（條件不符時不記，也不清掉舊記號）
                        let _ = store.mark_silver_start(&a.uid, pool, &part[0].record_id, part[0].time_ms, (env.now)().timestamp_millis());
                    }
                    pr.added = *single.added.get(GAME_SILVER).unwrap_or(&0);
                    pr.duplicates = part_len - pr.added;
                    *res.added.entry(GAME_SILVER.into()).or_default() += pr.added;
                    *res.skipped.entry(GAME_SILVER.into()).or_default() += pr.duplicates;
                    Ok(())
                }
                Err(e) if e.contains("與已有紀錄衝突") => Err(e),
                Err(_) => Err("資料庫寫入失敗，請核對本機資料庫權限或既有紀錄".into()),
            }
        });
        let reason = match out {
            Err(e) => {
                res.failures += 1;
                res.failed_pools.push(name.clone());
                format!("{e}，此池未寫入。")
            }
            Ok(()) => {
                res.succeeded_pools.push(name.clone());
                res.counts.insert(name.clone(), part_len);
                let mut r = if part_len == 0 {
                    "官方回傳空清單，請確認卡池。".to_string()
                } else if pr.added == 0 {
                    "全部已匯入。".to_string()
                } else {
                    String::new()
                };
                if !pr.note.is_empty() {
                    r = pr.note.clone() + &r;
                }
                if pr.retries > 0 {
                    r = format!("（遇限流已自動重試 {} 次）{r}", pr.retries);
                }
                r
            }
        };
        res.details.push(pr.summary(&name, &reason));
        if Instant::now() >= env.deadline {
            break;
        }
    }
    if n_pools > 1 {
        let mut parts = vec![if res.succeeded_pools.is_empty() { "成功：無".to_string() } else { format!("成功：{}", res.succeeded_pools.join("、")) }];
        if !res.failed_pools.is_empty() {
            parts.push(format!("仍需重試：{}", res.failed_pools.join("、")));
        }
        res.details.push(format!("卡池結果彙整｜{}", parts.join("；")));
    }
    if res.failures > 0 && res.counts.is_empty() {
        return Err(res.details.join("\n"));
    }
    Ok(res)
}

/// 一鍵本機取得入口字串（直接呼叫內建的 silver_oneclick 模組，不再需要旁邊的 exe）。
/// 只在記憶體中，回傳後由 read_input 清零。
pub fn oneclick_entry() -> Result<String, String> {
    let src = silver_oneclick::local::discover().map_err(|e| e.to_string())?;
    let produced = silver_oneclick::pipeline::produce(&src, &silver_oneclick::auth::OfficialAuth::default()).map_err(|e| e.to_string())?;
    let entry = produced.entry;
    if entry.trim().is_empty() {
        return Err("本機取得未產生有效字串，未寫入。請改用手動貼上完整字串。".into());
    }
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::temp_store;
    use crate::http::testserver;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    struct RecSleep(Mutex<Vec<Duration>>);
    impl Sleeper for RecSleep {
        fn sleep(&self, d: Duration) -> bool {
            self.0.lock().unwrap().push(d);
            true
        }
    }

    fn fixed_now() -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).unwrap()
    }

    #[test]
    fn dates() {
        let cases = [
            ("2025-03-04 05:06:07", "2025-03-04 05:06:07"),
            ("2025/3/4 5:06:07", "2025-03-04 05:06:07"),
            ("2025年3月4日 5時6分7秒", "2025-03-04 05:06:07"),
            ("03/04/2025 05:06 PM", "2025-03-04 17:06:00"),
            ("2025-03-04T05:06:07+08:00", "2025-03-04 05:06:07"),
            ("1741064767", "1741064767"),
            ("20250304050607", "2025-03-04 05:06:07"),
            ("2025-03-04 05:06:07 UTC+8", "2025-03-04 05:06:07"),
            ("Mar 4, 2025 5:06:07 PM", "2025-03-04 17:06:07"),
        ];
        for (raw, want) in cases {
            assert_eq!(parse_date(raw).map(|v| v.1), Some(want.to_string()), "{raw}");
        }
        assert!(parse_date("昨天").is_none());
        assert!(parse_date("1900-01-01 00:00:00").is_none());
    }

    #[test]
    fn levels_and_labels() {
        let e = |lv: &str, up: &str| SilverLog { level: lv.into(), is_up: up.into(), ..Default::default() };
        assert_eq!(parse_level("limited", &e("4", "")), Some((5, "f")));
        assert_eq!(parse_level("standard", &e("4", "")), Some((5, "")));
        assert_eq!(parse_level("limited", &e("3", "true")), Some((5, "f")));
        assert_eq!(parse_level("limited", &e("1.0", "")), Some((4, "")));
        assert_eq!(parse_level("limited", &SilverLog { rarity: "5★".into(), ..Default::default() }), Some((5, "")));
        assert_eq!(pool_of_label("限时剧目"), "limited");
        assert_eq!(pool_of_label("常駐獨白"), "smotive");
        assert_eq!(pool_of_label("Limited-Time Motive"), "motive");
        assert_eq!(pool_of_label("2001"), "limited");
    }

    #[test]
    fn csv_and_backup() {
        let rows = parse_csv("limited", "1,3,甲\n2,5UP,乙,2025-01-01 10:00:00\n").unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[1].rank, rows[1].item_type.as_str()), (5, "f"));
        assert!(parse_csv("limited", "1,3,=HYPERLINK()").is_err());
        assert!(parse_csv("", "1,3,甲").is_err());
        let b = parse_backup(r#"{"limited":[{"k":"n","c":10},{"k":"f","item":"乙","c":1}]}"#).unwrap();
        assert_eq!(b.len(), 11);
        assert_eq!(b[10].rank, 5);
        assert_eq!(b[0].rank, 0);
    }

    #[test]
    fn access_string() {
        let a = parse_access("123456|977|2001:abc.def|1001:x+y=", "").unwrap();
        assert_eq!(a.uid, "SP-977-123456");
        assert_eq!(a.region, "hmt");
        assert_eq!(a.pools.len(), 2);
        assert!(parse_access("https://x|977|2001:a", "").is_err());
        assert!(parse_access("1|999|2001:a", "").is_err());
        assert!(parse_access("1|977|2001:a|2001:b", "").is_err());
        assert!(parse_access("1|977|2001:a", "standard").is_err());
    }

    #[test]
    fn backoff() {
        let now = fixed_now();
        assert_eq!(backoff_429(1, "", now), Duration::from_secs(1));
        assert_eq!(backoff_429(3, "", now), Duration::from_secs(4));
        assert_eq!(backoff_429(9, "", now), Duration::from_secs(16));
        assert_eq!(backoff_429(1, "7", now), Duration::from_secs(7));
        assert_eq!(backoff_429(1, "999", now), Duration::from_secs(60));
    }

    #[test]
    fn direct_read_with_429_and_paging() {
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        let srv = testserver::start(move |r| {
            assert!(r.headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("authorization") && v == "Bearer GRANT.lim"));
            let i = h.fetch_add(1, Ordering::SeqCst);
            if i == 0 {
                return (429, vec![("Retry-After".into(), "2".into())], "{}".into());
            }
            let page = if r.path.contains("page=1&") { 1 } else { 2 };
            let rows = if page == 1 {
                serde_json::json!([{"item_name": "新角", "pool_type_name": "限時劇目", "level": 4, "date": "2025-03-04 10:00:02"}, {"item_name": "藍", "pool_type_name": "限時劇目", "level": 0, "date": "2025-03-04 10:00:01"}])
            } else {
                serde_json::json!([{"item_name": "紫", "pool_type_name": "", "level": "1", "date": "2025-03-04 10:00:00"}])
            };
            (200, vec![], serde_json::json!({"code": 0, "data": {"page": page, "total_page": 2, "log_data": rows, "next_cursor": if page == 1 {"c2"} else {""}}}).to_string())
        });
        let (_d, s) = temp_store();
        let sl = RecSleep(Mutex::new(vec![]));
        let env = DirectEnv { client: direct_client(), sleeper: &sl, base: Some(format!("{}/{{region}}", srv.base)), now: &fixed_now, deadline: Instant::now() + Duration::from_secs(60) };
        let r = read_input(&s, &env, "123|976|2001:GRANT.lim".into(), "", &|_| {}).unwrap();
        assert_eq!(r.added.get(GAME_SILVER), Some(&3));
        assert_eq!(r.failures, 0);
        assert!(r.details[0].contains("自動重試 1 次"), "{:?}", r.details);
        let waits = sl.0.lock().unwrap().clone();
        assert_eq!(waits, vec![Duration::from_secs(2), RATE_LIMIT.page_delay]);
        let reqs = srv.requests.lock().unwrap();
        assert!(reqs.iter().all(|q| q.path.starts_with("/asia/server/index.php/gacha/get_list?")));
        assert!(reqs[2].path.contains("cursor=c2"));
        drop(reqs);
        // 再讀一次：全部重複
        let r2 = read_input(&s, &env, "123|976|2001:GRANT.lim".into(), "", &|_| {}).unwrap();
        assert_eq!(r2.added.get(GAME_SILVER), Some(&0));
        assert!(r2.details[0].contains("全部已匯入"));
        let acc = s.accounts().unwrap().remove(0);
        let recs = s.pulls(acc.id, "").unwrap();
        assert_eq!(recs.len(), 3);
        assert_eq!(recs[2].item_name, "新角");
    }

    /// 假的官方紀錄伺服器：pages[i] = (第 i+1 頁的紀錄, total_page, 下一頁游標)。
    fn page_server(pages: Vec<(serde_json::Value, &'static str, &'static str)>) -> testserver::Server {
        testserver::start(move |r| {
            let n: usize = r.path.split("page=").nth(1).and_then(|x| x.split('&').next()).and_then(|x| x.parse().ok()).unwrap_or(1);
            let (rows, total, next) = pages.get(n - 1).cloned().unwrap_or((serde_json::json!([]), "", ""));
            (200, vec![], serde_json::json!({"code": 0, "data": {"page": n, "total_page": total, "log_data": rows, "next_cursor": next}}).to_string())
        })
    }
    fn lim(name: &str, level: i32, date: &str) -> serde_json::Value {
        serde_json::json!({"item_name": name, "pool_type_name": "限時劇目", "level": level, "date": date})
    }
    trait WithSeq {
        fn with_seq(self, n: i64) -> serde_json::Value;
    }
    impl WithSeq for serde_json::Value {
        fn with_seq(mut self, n: i64) -> serde_json::Value {
            self["seq_id"] = n.into();
            self
        }
    }

    #[test]
    fn complete_read_marks_the_start_and_early_stop_does_not() {
        let full = vec![
            (serde_json::json!([lim("Cinderella", 4, "2026-12-20 10:00:02").with_seq(3), lim("x", 0, "2026-12-20 10:00:01").with_seq(2)]), "2", "c2"),
            (serde_json::json!([lim("y", 0, "2026-12-20 10:00:00").with_seq(1)]), "2", ""),
        ];
        let first_ms = parse_date("2026-12-20 10:00:00").unwrap().0;
        let run = |pages: Vec<(serde_json::Value, &'static str, &'static str)>, s: &Store| {
            let srv = page_server(pages);
            let sl = RecSleep(Mutex::new(vec![]));
            let env = DirectEnv { client: direct_client(), sleeper: &sl, base: Some(format!("{}/{{region}}", srv.base)), now: &fixed_now, deadline: Instant::now() + Duration::from_secs(60) };
            read_input(s, &env, "123|976|2001:GRANT.lim".into(), "", &|_| {}).unwrap();
        };
        // 完整讀到最後一頁：記下
        let (_d, s) = temp_store();
        run(full.clone(), &s);
        let acc = s.accounts().unwrap().remove(0);
        assert_eq!(s.silver_starts(acc.id).unwrap().get("limited"), Some(&("1".to_string(), first_ms)));
        // 之後的讀取（官方有原生序號，只多了新紀錄）提早停止（第 2 頁與前頁相同）：記號不被清掉
        let mut again = full.clone();
        again[0].0 = serde_json::json!([lim("z", 0, "2026-12-21 10:00:00").with_seq(4), lim("Cinderella", 4, "2026-12-20 10:00:02").with_seq(3)]);
        again[1].0 = again[0].0.clone();
        run(again, &s);
        assert!(s.silver_starts(acc.id).unwrap().contains_key("limited"));
        // 刪帳號一起清掉
        s.delete_account(acc.id).unwrap();
        assert!(s.silver_starts(acc.id).unwrap().is_empty());

        // 總頁數 3、第 2 頁就是空的：提早停止，不記
        let (_d2, s2) = temp_store();
        let mut short = full.clone();
        short[0].1 = "3";
        short[1] = (serde_json::json!([]), "3", "");
        run(short, &s2);
        let acc2 = s2.accounts().unwrap().remove(0);
        assert_eq!(s2.pulls(acc2.id, "").unwrap().len(), 2);
        assert!(s2.silver_starts(acc2.id).unwrap().is_empty());

        // 最早一筆已超過安全天數：不記
        let (_d3, s3) = temp_store();
        let mut old = full.clone();
        old[1].0 = serde_json::json!([lim("y", 0, "2026-07-01 10:00:00").with_seq(1)]);
        run(old, &s3);
        let acc3 = s3.accounts().unwrap().remove(0);
        assert!(s3.silver_starts(acc3.id).unwrap().is_empty());
    }

    #[test]
    fn strict_pages_import_marks_the_start_but_csv_does_not() {
        let (_d, s) = temp_store();
        let pages = serde_json::json!([
            {"number": 1, "code": 0, "data": {"page": 1, "total_page": 1, "log_data": [lim("Rex", 3, "2026-12-22 00:00:01"), lim("x", 0, "2026-12-22 00:00:00")]}}
        ]);
        let now = fixed_now().timestamp_millis();
        import_manual_at(&s, "p1", "limited", "", Some(&pages), now).unwrap();
        let acc = s.accounts().unwrap().remove(0);
        let before = s.silver_starts(acc.id).unwrap();
        assert_eq!(before.get("limited"), Some(&("1".to_string(), parse_date("2026-12-22 00:00:00").unwrap().0)));
        // 同一個卡池已有 CSV 紀錄：來源不全是官方，逐頁匯入也不記
        let (_d2, s2) = temp_store();
        import_manual_at(&s2, "p1", "limited", "10,3,y", None, now).unwrap();
        import_manual_at(&s2, "p1", "limited", "", Some(&pages), now).unwrap();
        let acc2 = s2.accounts().unwrap().remove(0);
        assert!(s2.silver_starts(acc2.id).unwrap().is_empty());
    }

    #[test]
    fn direct_expired_reports_without_secret() {
        let srv = testserver::start(|_| (200, vec![], r#"{"code":-7399,"msg":"token GRANTSECRET bad"}"#.into()));
        let (_d, s) = temp_store();
        let sl = RecSleep(Mutex::new(vec![]));
        let env = DirectEnv { client: direct_client(), sleeper: &sl, base: Some(srv.base.clone()), now: &fixed_now, deadline: Instant::now() + Duration::from_secs(60) };
        let e = read_input(&s, &env, "123|976|2001:GRANTSECRET".into(), "", &|_| {}).unwrap_err();
        assert!(e.contains("官方未接受紀錄授權"));
        assert!(!e.contains("GRANTSECRET") && !e.contains("123|"));
    }

    #[test]
    fn strict_pages() {
        let pages = serde_json::json!([
            {"number": 1, "code": 0, "data": {"page": 1, "total_page": 2, "log_data": [{"item_name": "乙", "pool_type_name": "限時劇目", "level": 3, "date": "2025-01-02 00:00:00"}]}},
            {"number": 2, "code": 0, "data": {"page": 2, "total_page": 2, "log_data": [{"item_name": "甲", "pool_type_name": "限時劇目", "level": 0, "date": "2025-01-01 00:00:00"}]}}
        ]);
        let rows = parse_pages("limited", &pages_from_json(&pages).unwrap(), true).unwrap();
        assert_eq!(rows.iter().map(|r| (r.record_id.as_str(), r.name.as_str())).collect::<Vec<_>>(), vec![("1", "甲"), ("2", "乙")]);
        assert!(parse_pages("standard", &pages_from_json(&pages).unwrap(), true).is_err());
    }
}
