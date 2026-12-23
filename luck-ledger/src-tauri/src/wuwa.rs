//! 鳴潮：從遊戲記錄檔（明文）或使用者貼上的網址取得喚取紀錄網址，再向官方紀錄 API 取回紀錄。
//!
//! 做法參考 ningnao/wuthering-waves-gacha-record（MIT）的公開行為，程式為本專案自寫：
//! - 紀錄頁網址：https://aki-gm-resources(-oversea).aki-game.(com|net)/aki/gacha/index.html#/record?...
//! - 紀錄 API：POST https://gmserver-api.aki-game2.(com|net)/gacha/record/query（JSON）
//!
//! 安全與界線：
//! - 只讀記錄檔的明文內容。新版遊戲的 Client.log 有官方加的混淆，本程式不解碼（不繞過官方保護），
//!   讀不到時請使用者自己貼網址。
//! - 網址主機只接受上面兩個官方網域；實際請求的主機來自內建對照表，只取網址參數。
//! - record_id（等同臨時授權）只放在記憶體，不寫入資料庫、紀錄或錯誤訊息。
//! - 官方紀錄沒有唯一編號：以「卡池＋時間＋同一秒內第幾筆」編號；同一秒的十連依官方回傳順序。

use crate::db::{Account, Store};
use crate::games::{pool_type_name, GAME_WUWA};
use crate::http::{do_request, HttpError, Sleeper, USER_AGENT};
use crate::jobs::Reporter;
use crate::record::ImportRow;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

pub const ERR_EXPIRED: &str = "喚取紀錄網址已過期（大約 1 小時內有效），請在遊戲內重新開啟一次喚取紀錄頁後再更新";
pub const ERR_NOT_FOUND: &str =
    "遊戲記錄檔裡找不到喚取紀錄網址。請先在遊戲內開啟一次喚取紀錄頁；若仍找不到，新版遊戲的記錄檔可能已加密（本程式不解密），可改為貼上喚取紀錄網址";
pub const ERR_PLAYER_MISMATCH: &str = "喚取紀錄網址屬於另一個帳號，已中止且未寫入任何資料";

/// 卡池類型（官方 cardPoolType）；沒有 7。
pub const POOL_TYPES: [&str; 12] = ["1", "2", "3", "4", "5", "6", "8", "9", "10", "11", "12", "13"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WuwaUrl {
    pub oversea: bool,
    pub server_id: String,
    pub player_id: String,
    pub lang: String,
    pub record_id: String,
    pub resources_id: String,
}

fn re_url() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#"https://aki-gm-resources(?:-oversea)?\.aki-game\.(?:net|com)/aki/gacha/index\.html#/record[^"\s<>']*"#).unwrap())
}
fn re_safe() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[A-Za-z0-9_.\-]{1,128}$").unwrap())
}

/// 驗證並拆解紀錄頁網址；不合格回傳 None。
pub fn parse_url(raw: &str) -> Option<WuwaUrl> {
    let raw = raw.trim();
    let m = re_url().find(raw)?;
    // 參數在 # 之後，拿掉 # 才能用一般的方式解析
    let u = url::Url::parse(&m.as_str().replacen('#', "", 1)).ok()?;
    if u.scheme() != "https" || !u.username().is_empty() || u.password().is_some() {
        return None;
    }
    let oversea = match u.host_str()? {
        "aki-gm-resources-oversea.aki-game.net" => true,
        "aki-gm-resources.aki-game.com" => false,
        _ => return None,
    };
    let q: HashMap<String, String> = u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    let get = |k: &str| q.get(k).cloned().unwrap_or_default();
    let w = WuwaUrl { oversea, server_id: get("svr_id"), player_id: get("player_id"), lang: get("lang"), record_id: get("record_id"), resources_id: get("resources_id") };
    for v in [&w.server_id, &w.player_id, &w.lang, &w.record_id, &w.resources_id] {
        if !re_safe().is_match(v) {
            return None;
        }
    }
    if !w.player_id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(w)
}

/// 官方 API 端點；base_override 只供測試。
pub fn endpoint(oversea: bool, base_override: Option<&str>) -> String {
    let base = match base_override {
        Some(b) => b.trim_end_matches('/').to_string(),
        None => if oversea { "https://gmserver-api.aki-game2.net" } else { "https://gmserver-api.aki-game2.com" }.to_string(),
    };
    base + "/gacha/record/query"
}

/// 遊戲資料夾底下可能有紀錄網址的記錄檔（接受安裝根目錄或「Wuthering Waves Game」資料夾）。
pub fn log_files(folder: &Path) -> Vec<PathBuf> {
    let mut roots = vec![folder.to_path_buf(), folder.join("Wuthering Waves Game")];
    if folder.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("Client")).unwrap_or(false) {
        if let Some(p) = folder.parent() {
            roots.push(p.to_path_buf());
        }
    }
    let mut out = vec![];
    for r in roots {
        let mut c = vec![r.join("Client").join("Saved").join("Logs").join("Client.log")];
        for sdk in ["KrPcSdk_Global", "KrPcSdk_Mainland"] {
            c.push(r.join("Client").join("Binaries").join("Win64").join("ThirdParty").join(sdk).join("KRSDKRes").join("KRSDKWebView").join("debug.log"));
        }
        out.extend(c.into_iter().filter(|p| p.is_file()));
    }
    out
}

/// 只讀檔案尾端（記錄檔可能很大；網址在最近開啟紀錄頁時寫入）。
fn read_tail(p: &Path, max: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(p).ok()?;
    let len = f.metadata().ok()?.len();
    if len > max {
        f.seek(SeekFrom::Start(len - max)).ok()?;
    }
    let mut b = vec![];
    f.take(max).read_to_end(&mut b).ok()?;
    Some(String::from_utf8_lossy(&b).into_owned())
}

/// 從記錄檔找出最新的紀錄頁網址（新的檔案優先、檔案內取最後一筆）。只認明文。
pub fn find_url_in_logs(folder: &Path) -> Result<Option<WuwaUrl>, String> {
    if !folder.is_dir() {
        return Err(format!("找不到遊戲資料夾：{}", folder.display()));
    }
    let mut files = log_files(folder);
    if files.is_empty() {
        return Err("這個資料夾底下沒有鳴潮的記錄檔，請選遊戲的安裝資料夾（裡面有「Wuthering Waves Game」或 Client 資料夾）".into());
    }
    files.sort_by_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
    for f in files {
        let Some(text) = read_tail(&f, 64 << 20) else { continue };
        if let Some(u) = re_url().find_iter(&text).filter_map(|m| parse_url(m.as_str())).last() {
            return Ok(Some(u));
        }
    }
    Ok(None)
}

fn classify(status: u16, body: &[u8]) -> Result<(), HttpError> {
    if status >= 500 {
        return Err(HttpError::Retry(format!("HTTP {status}")));
    }
    let v: Value = serde_json::from_slice(body).map_err(|_| HttpError::Permanent(format!("伺服器回應格式錯誤（HTTP {status}）")))?;
    match v["code"].as_i64() {
        Some(0) => Ok(()),
        // 網址過期或參數不對時官方回非 0 的 code
        Some(_) => Err(HttpError::Permanent(ERR_EXPIRED.into())),
        None => Err(HttpError::Permanent("伺服器回應格式錯誤".into())),
    }
}

/// 官方時間沒有時區：國服為 UTC+8；國際服各區時區不同、網址也沒有標示，一律以 UTC+8 估算毫秒（原字串照存）。
fn time_ms(t: &str) -> i64 {
    chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S")
        .ok()
        .and_then(|nd| nd.and_local_timezone(chrono::FixedOffset::east_opt(8 * 3600).unwrap()).single())
        .map(|d| d.timestamp_millis())
        .unwrap_or(0)
}

fn flex(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// 一個卡池的官方回應（新到舊）轉成列；以「時間＋同一秒內第幾筆」編號。
pub fn rows_of(player: &str, pool_type: &str, list: &[Value]) -> Result<Vec<ImportRow>, String> {
    let mut out = vec![];
    let mut seen: HashMap<String, usize> = HashMap::new();
    for it in list.iter().rev() {
        let t = flex(&it["time"]);
        if t.is_empty() {
            return Err("伺服器回傳的紀錄缺少時間".into());
        }
        let rank: i32 = flex(&it["qualityLevel"]).parse().map_err(|_| "伺服器回傳的稀有度不是整數".to_string())?;
        let n = seen.entry(t.clone()).or_default();
        let compact: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
        let rid = format!("{compact}-{:02}", *n);
        *n += 1;
        let cnt = flex(&it["count"]);
        let raw = json!({"cardPoolType": it["cardPoolType"], "resourceId": it["resourceId"], "qualityLevel": it["qualityLevel"], "resourceType": it["resourceType"], "name": it["name"], "count": it["count"], "time": it["time"]});
        out.push(ImportRow {
            game: GAME_WUWA.into(),
            uid: player.into(),
            native_type: pool_type.into(),
            pool_id: pool_type.into(),
            record_id: rid,
            item_id: flex(&it["resourceId"]),
            name: flex(&it["name"]),
            item_type: flex(&it["resourceType"]),
            lang: String::new(),
            time_raw: t.clone(),
            time_ms: time_ms(&t),
            rank,
            count: if cnt.is_empty() { 1 } else { cnt.parse().unwrap_or(1) },
            raw: raw.to_string(),
        });
    }
    Ok(out)
}

pub struct WuwaEnv<'a> {
    pub client: reqwest::blocking::Client,
    pub sleeper: &'a dyn Sleeper,
    pub base: Option<String>,
}

/// 取回一個卡池的全部紀錄（官方一次回傳保留期內的全部）。
fn fetch_pool(env: &WuwaEnv, u: &WuwaUrl, pool_type: &str) -> Result<Vec<Value>, String> {
    let body = json!({
        "cardPoolId": u.resources_id,
        "cardPoolType": pool_type.parse::<i64>().unwrap_or(0),
        "languageCode": if u.lang.is_empty() { "zh-Hant" } else { &u.lang },
        "playerId": u.player_id,
        "recordId": u.record_id,
        "serverId": u.server_id,
    })
    .to_string();
    let ep = endpoint(u.oversea, env.base.as_deref());
    let (_, raw) = do_request(
        &env.client,
        &|c| c.post(&ep).header("User-Agent", USER_AGENT).header("Content-Type", "application/json").body(body.clone()),
        &classify,
        &[&u.record_id],
        env.sleeper,
    )
    .map_err(|e| e.message())?;
    let v: Value = serde_json::from_slice(&raw).map_err(|_| "伺服器回應格式錯誤".to_string())?;
    Ok(v["data"].as_array().cloned().unwrap_or_default())
}

/// 決定網址：貼上的網址優先；否則讀遊戲資料夾（帶了就存起來，沒帶用上次存的）。
pub fn resolve_url(store: &Store, acc: Option<&Account>, input: &str) -> Result<(WuwaUrl, Option<String>), String> {
    let input = input.trim().trim_matches('"');
    if input.starts_with("https://") {
        return parse_url(input).map(|u| (u, None)).ok_or_else(|| "這不是鳴潮的喚取紀錄網址（要以 https://aki-gm-resources 開頭）".to_string());
    }
    let folder = if !input.is_empty() {
        input.to_string()
    } else if let Some(a) = acc {
        store.account_extra(a.id, "gameFolder")?
    } else {
        String::new()
    };
    if folder.is_empty() {
        return Err("請選擇鳴潮的安裝資料夾，或貼上喚取紀錄網址".into());
    }
    let u = find_url_in_logs(Path::new(&folder))?.ok_or(ERR_NOT_FOUND)?;
    Ok((u, Some(folder)))
}

/// 同步：acc 為 None 時依網址裡的玩家 ID 建立（或找到）帳號。回傳 (帳號 ID, 新增筆數)。
pub fn sync(store: &Store, acc: Option<&Account>, input: &str, env: &WuwaEnv, rep: &dyn Reporter) -> Result<(i64, i64), String> {
    rep.stage("尋找喚取紀錄網址…");
    let (u, folder) = resolve_url(store, acc, input)?;
    if let Some(a) = acc {
        let uid = if a.uid.is_empty() { &a.role_id } else { &a.uid };
        if uid != &u.player_id {
            return Err(ERR_PLAYER_MISMATCH.into());
        }
    }
    // 先把全部卡池抓完再寫入：網址中途過期時不會只寫一半
    let mut all = vec![];
    for (i, nt) in POOL_TYPES.iter().enumerate() {
        if rep.cancelled() {
            return Err("已取消".into());
        }
        if i > 0 && !env.sleeper.sleep(Duration::from_millis(300)) {
            return Err("已取消".into());
        }
        rep.stage(&format!("讀取 {}…", pool_type_name(GAME_WUWA, nt)));
        let list = fetch_pool(env, &u, nt)?;
        all.extend(rows_of(&u.player_id, nt, &list)?);
    }
    let id = match acc {
        Some(a) => a.id,
        None => store.ensure_account(GAME_WUWA, &u.player_id)?,
    };
    if let Some(f) = folder {
        store.set_account_extra(id, "gameFolder", &f)?;
    }
    let n = store.insert_sync_rows(id, GAME_WUWA, &all, "api")?;
    rep.added(n);
    store.touch_sync(id)?;
    Ok((id, n))
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::temp_store;
    use crate::http::{self, testserver};
    use crate::jobs::NullReporter;

    struct NoSleep;
    impl Sleeper for NoSleep {
        fn sleep(&self, _: Duration) -> bool {
            true
        }
    }

    const URL: &str = "https://aki-gm-resources-oversea.aki-game.net/aki/gacha/index.html#/record?svr_id=abc123&player_id=500123456&lang=zh-Hant&gacha_id=100003&gacha_type=1&svr_area=global&record_id=SECRETrecord0001&resources_id=917dfa695d6c6634ee4e972bb9168f6a";

    #[test]
    fn url_whitelist() {
        let u = parse_url(URL).unwrap();
        assert!(u.oversea);
        assert_eq!(u.player_id, "500123456");
        assert_eq!(u.record_id, "SECRETrecord0001");
        assert!(parse_url(&format!("log line {URL} tail")).is_some(), "記錄檔裡的網址");
        assert!(parse_url(&URL.replace("aki-game.net", "evil.net")).is_none());
        assert!(parse_url(&URL.replace("https", "http")).is_none());
        assert!(parse_url(&URL.replace("player_id=500123456", "player_id=<x>")).is_none());
        assert!(!parse_url(&URL.replace("-oversea.aki-game.net", ".aki-game.com")).unwrap().oversea);
    }

    #[test]
    fn ids_by_time_and_order() {
        let it = |t: &str, n: &str, q: i64| json!({"cardPoolType": "角色活動喚取", "resourceId": 1402, "qualityLevel": q, "resourceType": "角色", "name": n, "count": 1, "time": t});
        // 官方新到舊：同一秒的十連依回傳順序
        let list = vec![it("2026-01-02 10:00:00", "c", 4), it("2026-01-02 10:00:00", "b", 3), it("2026-01-01 09:00:00", "a", 5)];
        let rows = rows_of("1", "1", &list).unwrap();
        assert_eq!(rows.iter().map(|r| r.record_id.as_str()).collect::<Vec<_>>(), vec!["20260101090000-00", "20260102100000-00", "20260102100000-01"]);
        assert_eq!(rows[0].name, "a");
        assert_eq!(rows[2].name, "c");
        // 同一份資料再算一次，編號一樣（重複更新不會多出紀錄）
        assert_eq!(rows_of("1", "1", &list).unwrap(), rows);
    }

    #[test]
    fn finds_plain_url_in_logs_only() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("Wuthering Waves Game").join("Client").join("Saved").join("Logs");
        std::fs::create_dir_all(&logs).unwrap();
        // 加密（看起來不是文字）的記錄檔：找不到，也不會嘗試解碼
        let garbled: Vec<u8> = URL.bytes().map(|b| b ^ 0xA5).collect();
        std::fs::write(logs.join("Client.log"), &garbled).unwrap();
        assert_eq!(find_url_in_logs(dir.path()).unwrap(), None);
        std::fs::write(logs.join("Client.log"), format!("[x] open {}\n[y] open {}\n", URL.replace("SECRETrecord0001", "old0"), URL)).unwrap();
        assert_eq!(find_url_in_logs(dir.path()).unwrap().unwrap().record_id, "SECRETrecord0001", "取最後一筆");
    }

    #[test]
    fn sync_against_mock_and_secret_not_leaked() {
        let srv = testserver::start(|r| {
            assert_eq!(r.method, "POST");
            let b: Value = serde_json::from_str(&r.body).unwrap();
            assert_eq!(b["recordId"], "SECRETrecord0001");
            let list = if b["cardPoolType"] == 1 {
                json!([{"cardPoolType": "角色活動喚取", "resourceId": 1404, "qualityLevel": 5, "resourceType": "角色", "name": "忌炎", "count": 1, "time": "2026-01-02 10:00:00"},
                       {"cardPoolType": "角色活動喚取", "resourceId": 21010013, "qualityLevel": 3, "resourceType": "武器", "name": "x", "count": 1, "time": "2026-01-02 10:00:00"}])
            } else {
                json!([])
            };
            (200, vec![], json!({"code": 0, "message": "success", "data": list}).to_string())
        });
        let (_d, s) = temp_store();
        let env = WuwaEnv { client: http::client(), sleeper: &NoSleep, base: Some(srv.base.clone()) };
        let rep = NullReporter::default();
        let (id, n) = sync(&s, None, URL, &env, &rep).unwrap();
        assert_eq!(n, 2);
        let acc = s.account(id).unwrap();
        assert_eq!(acc.uid, "500123456");
        assert!(!acc.last_sync.is_empty(), "成功後記下更新時間（自動更新的前提）");
        let recs = s.pulls(id, "").unwrap();
        assert_eq!(recs.iter().filter(|r| r.tier == 3).count(), 1);
        // 再更新一次不重複
        assert_eq!(sync(&s, Some(&acc), URL, &env, &rep).unwrap().1, 0);
        // 別人的網址：中止
        let other = URL.replace("player_id=500123456", "player_id=999");
        assert_eq!(sync(&s, Some(&acc), &other, &env, &rep).unwrap_err(), ERR_PLAYER_MISMATCH);
        // 資料庫裡沒有 record_id
        let raw: String = s.conn().query_row("SELECT group_concat(raw_json) FROM records", [], |r| r.get(0)).unwrap();
        assert!(!raw.contains("SECRETrecord0001"));
    }

    #[test]
    fn expired_url_message() {
        let srv = testserver::start(|_| (200, vec![], json!({"code": -1, "message": "record_id SECRETrecord0001 invalid"}).to_string()));
        let (_d, s) = temp_store();
        let env = WuwaEnv { client: http::client(), sleeper: &NoSleep, base: Some(srv.base.clone()) };
        let e = sync(&s, None, URL, &env, &NullReporter::default()).unwrap_err();
        assert_eq!(e, ERR_EXPIRED);
        assert_eq!(s.record_count().unwrap(), 0);
    }
}
