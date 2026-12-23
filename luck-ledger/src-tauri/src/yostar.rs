//! 明日方舟日／英／韓服（Yostar 帳號中心的尋訪紀錄，2026 年 1 月起提供）。
//!
//! 取得方式：程式開一個只能停在該服帳號中心網域的登入視窗，使用者自己登入（驗證碼也由使用者自己處理）；
//! 登入後程式讀取這個視窗對帳號中心網域的 cookie，再由後端呼叫帳號中心頁面本身使用的介面：
//! `/api/user/game-list`、`/api/game/gacha-types?key=ark`、`/api/game/gachas?key=ark&index=&size=&type=`。
//! 介面與欄位參考 arknights-gacha/Arknights-Global-Gacha-Helper-App 與 Arknights-Global-Gacha-Analyze（皆 MIT，
//! 只參考公開行為，沒有使用其程式碼），並以帳號中心公開的前端 JS 交叉核對（2026-12-23）。
//!
//! 安全：
//! - 登入視窗沒有任何 Tauri IPC 權限（capabilities 只給 main），導覽限制在該服帳號中心的網域，另開視窗一律擋下。
//! - 程式不讀、不記錄帳號、密碼與驗證碼；只在使用者登入後讀 cookie。
//! - cookie 以 DPAPI 加密存在資料庫（和其他遊戲的帳號 token 相同），過期就請使用者重新登入；
//!   登入視窗的 WebView2 資料放在獨立資料夾，可以一鍵清除。
//! - cookie、UID 不進錯誤訊息與記錄；只連白名單上的三個帳號中心網域。

use crate::db::{Account, Store};
use crate::games::{pool_type_name, GAME_ARKNIGHTS_YOSTAR};
use crate::http::{self, clean_reqwest_err, redact, Sleeper, USER_AGENT};
use crate::jobs::Reporter;
use crate::record::ImportRow;
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Server {
    /// 存在 accounts.server
    pub code: &'static str,
    pub label: &'static str,
    pub base: &'static str,
    /// 帳號中心的 lang 標頭
    pub lang: &'static str,
}

pub const SERVERS: [Server; 3] = [
    Server { code: "jp", label: "日服", base: "https://account.yostar.co.jp", lang: "ja" },
    Server { code: "en", label: "國際服（英文）", base: "https://account.yo-star.com", lang: "en" },
    Server { code: "kr", label: "韓服", base: "https://account.yostar.kr", lang: "kr" },
];

pub fn server(code: &str) -> Option<Server> {
    SERVERS.iter().copied().find(|s| s.code == code)
}

/// 登入視窗可以停留的網址：只有該服帳號中心（https、主機完全相同）。
/// 帳號中心頁面載入的圖片、腳本與驗證碼元件是子資源，不受這個限制；這裡管的是整頁導覽。
pub fn navigation_allowed(base: &str, url: &url::Url) -> bool {
    if url.as_str() == "about:blank" {
        return true;
    }
    let Ok(b) = url::Url::parse(base) else { return false };
    url.scheme() == b.scheme() && url.host_str().is_some() && url.host_str() == b.host_str() && url.port_or_known_default() == b.port_or_known_default()
}

/// 登入後帳號中心會停在 /user 底下（未登入時是登入頁）。
pub fn looks_logged_in(base: &str, url: &url::Url) -> bool {
    navigation_allowed(base, url) && (url.path() == "/user" || url.path().starts_with("/user/"))
}

/// 只留名稱與值都是 cookie 合法字元的項目，組成 Cookie 標頭。
pub fn cookie_header(pairs: &[(String, String)]) -> String {
    let ok_name = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic() && !b"()<>@,;:\\\"/[]?={}".contains(&b));
    let ok_val = |s: &str| s.bytes().all(|b| b.is_ascii_graphic() && b != b';' && b != b',' && b != b'"' && b != b'\\');
    pairs.iter().filter(|(k, v)| ok_name(k) && ok_val(v)).map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ")
}

/// 帳號中心的錯誤碼：這幾個會讓官方頁面登出（帳號中心前端 JS），視同登入失效。
const LOGOUT_CODES: [i64; 3] = [400214, 100131, 100141];
pub const EXPIRED: &str = "Yostar 登入已失效，請按「登入」重新登入一次";

pub struct Api<'a> {
    pub client: reqwest::blocking::Client,
    /// 帳號中心網址；測試換成本機模擬伺服器
    pub base: String,
    pub lang: &'static str,
    pub cookie: String,
    pub sleeper: &'a dyn Sleeper,
    /// 每次請求之間的間隔
    pub gap: Duration,
}

impl Api<'_> {
    fn secrets(&self) -> Vec<&str> {
        let mut v = vec![self.cookie.as_str()];
        v.extend(self.cookie.split("; ").filter_map(|kv| kv.split_once('=').map(|(_, v)| v)).filter(|v| v.len() >= 6));
        v
    }

    /// GET 並解析 {code, data}；5xx、429 與連線錯誤依退避重試（最多 5 次）。
    pub fn get(&self, path_q: &str) -> Result<Value, String> {
        let url = format!("{}{path_q}", self.base);
        let secrets = self.secrets();
        let mut last = String::new();
        for attempt in 1..=http::MAX_ATTEMPTS {
            let res = self
                .client
                .get(&url)
                .header("User-Agent", USER_AGENT)
                .header("Accept", "application/json")
                .header("lang", self.lang)
                .header("Cookie", &self.cookie)
                .send();
            match res {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let body = resp.bytes().map(|b| b.to_vec()).map_err(|e| clean_reqwest_err(&e, &secrets))?;
                    if status == 401 || status == 403 {
                        return Err(EXPIRED.into());
                    }
                    if status < 500 && status != 429 {
                        let v: Value = serde_json::from_slice(&body).map_err(|_| format!("帳號中心回應無法解析（HTTP {status}）"))?;
                        let code = v["code"].as_i64().unwrap_or(-1);
                        if code == 0 {
                            return Ok(v["data"].clone());
                        }
                        if LOGOUT_CODES.contains(&code) {
                            return Err(EXPIRED.into());
                        }
                        let msg = v["message"].as_str().or(v["msg"].as_str()).unwrap_or("");
                        return Err(redact(&format!("帳號中心回傳錯誤（HTTP {status} / {code}）：{msg}"), &secrets));
                    }
                    last = if status == 429 { "帳號中心要求放慢（HTTP 429）".into() } else { format!("HTTP {status}") };
                }
                Err(e) => last = clean_reqwest_err(&e, &secrets),
            }
            let wait = if last.contains("429") { http::backoff_delay(attempt + 2) } else { http::backoff_delay(attempt) };
            if attempt < http::MAX_ATTEMPTS && !self.sleeper.sleep(wait) {
                return Err("已取消".into());
            }
        }
        Err(last)
    }

    /// 由 game-list 找出明日方舟角色：(uid, 暱稱)。
    pub fn identify(&self) -> Result<(String, String), String> {
        let d = self.get("/api/user/game-list")?;
        let ark = d.as_array().and_then(|a| a.iter().find(|g| g["key"].as_str() == Some("ark"))).ok_or("這個 Yostar 帳號沒有綁定明日方舟")?;
        let p = &ark["playerInfo"];
        let uid = flex(&p["uid"]);
        if uid.is_empty() {
            return Err("這個 Yostar 帳號沒有明日方舟角色資料".into());
        }
        let nick = ["nickname", "nickName", "name"].iter().map(|k| flex(&p[*k])).find(|s| !s.is_empty()).unwrap_or_default();
        Ok((uid, nick))
    }

    fn pace(&self) -> Result<(), String> {
        if !self.gap.is_zero() && !self.sleeper.sleep(self.gap) {
            return Err("已取消".into());
        }
        Ok(())
    }
}

fn flex(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// 卡池 ID 前綴 → 分類（分法同 Arknights-Global-Gacha-Analyze 的 classifyPool）。
pub fn classify(pool_id: &str) -> &'static str {
    let p = pool_id.to_ascii_uppercase();
    let has = |pre: &[&str]| pre.iter().any(|x| p.starts_with(x));
    if has(&["ATTAIN_CLASSIC", "CLASSIC_ATTAIN", "ATTAIN", "BOOT"]) {
        "other"
    } else if has(&["CLASSIC", "FESCLASSIC", "CLASSIC_DOUBLE"]) {
        "classic"
    } else if has(&["LIMITED"]) {
        "limited"
    } else if has(&["LINKAGE"]) {
        "linkage"
    } else if has(&["NORM", "SINGLE", "DOUBLE", "SPECIAL"]) {
        "standard"
    } else {
        "other"
    }
}

/// 星數：rarity（0 起算，5 = 6★）優先；沒有時讀 star（「6星」「★6」或數字 6）。
fn stars_of(it: &Value) -> Option<i32> {
    if let Some(r) = it["rarity"].as_i64().or_else(|| it["rarity"].as_str().and_then(|s| s.trim().parse().ok())) {
        return (0..=5).contains(&r).then_some(r as i32 + 1);
    }
    let s = flex(&it["star"]);
    let d: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    d.parse::<i32>().ok().filter(|n| (1..=6).contains(n))
}

/// 一個類型（官方的分頁）依官方順序（新到舊）的紀錄 → 通用列。
///
/// 官方紀錄沒有唯一 ID；同一次十連的十筆時間（at，Unix 秒）相同。編號用「時間毫秒-同一時間內的第幾抽」，
/// 同一時間內照官方順序反過來編（官方新的在前，所以最後一筆是最早抽到的，編 0）。
pub fn to_rows(uid: &str, list: &[Value]) -> Result<Vec<ImportRow>, String> {
    let mut out = Vec::with_capacity(list.len());
    let mut i = 0;
    while i < list.len() {
        let at = at_of(&list[i])?;
        let mut j = i;
        while j < list.len() && at_of(&list[j])? == at {
            j += 1;
        }
        let n = j - i;
        for (k, it) in list[i..j].iter().enumerate() {
            let pos = n - 1 - k;
            let stars = stars_of(it).ok_or("帳號中心回傳的紀錄缺少稀有度")?;
            let pool_id = flex(&it["poolId"]);
            let ms = at * 1000;
            let raw = json!({"poolId": it["poolId"], "poolName": it["poolName"], "charId": it["charId"], "charName": it["charName"], "rarity": it["rarity"], "star": it["star"], "isNew": it["isNew"], "at": it["at"], "atStr": it["atStr"]});
            out.push(ImportRow {
                game: GAME_ARKNIGHTS_YOSTAR.into(),
                uid: uid.into(),
                native_type: classify(&pool_id).into(),
                pool_id,
                record_id: format!("{ms}-{pos}"),
                item_id: flex(&it["charId"]),
                name: flex(&it["charName"]),
                item_type: flex(&it["poolName"]),
                lang: String::new(),
                time_raw: flex(&it["atStr"]),
                time_ms: ms,
                rank: stars,
                count: 1,
                raw: raw.to_string(),
            });
        }
        i = j;
    }
    Ok(out)
}

fn at_of(it: &Value) -> Result<i64, String> {
    let at = it["at"].as_i64().or_else(|| it["at"].as_str().and_then(|s| s.trim().parse().ok())).ok_or("帳號中心回傳的紀錄缺少時間")?;
    // 有的來源給毫秒：一律換成秒
    Ok(if at > 100_000_000_000 { at / 1000 } else { at })
}

const PAGE_SIZE: usize = 100;
const MAX_PAGES: usize = 500;

/// 同步一個帳號：每個類型從第一頁讀到最後一頁（官方只保留約 90 天，量不大），寫入時重複的自動略過。
pub fn sync(store: &Store, acc: &Account, api: &Api, rep: &dyn Reporter) -> Result<i64, String> {
    let (uid, _) = api.identify()?;
    if uid != acc.uid {
        return Err("登入的 Yostar 帳號和這個帳號的明日方舟角色不同，沒有寫入任何紀錄".into());
    }
    fetch_all(store, acc, api, rep)
}

/// 已確認過角色後，讀取全部類型並寫入。
fn fetch_all(store: &Store, acc: &Account, api: &Api, rep: &dyn Reporter) -> Result<i64, String> {
    let uid = acc.uid.clone();
    api.pace()?;
    let d = api.get("/api/game/gacha-types?key=ark")?;
    let types: Vec<String> = d["types"]
        .as_array()
        .map(|a| a.iter().map(|t| if t.is_object() { flex(&t["type"]) } else { flex(t) }).filter(|t| !t.is_empty()).collect())
        .unwrap_or_default();
    let mut total = 0i64;
    for t in types {
        let mut list: Vec<Value> = vec![];
        let enc: String = url::form_urlencoded::byte_serialize(t.as_bytes()).collect();
        for page in 1..=MAX_PAGES {
            if rep.cancelled() {
                return Err("已取消".into());
            }
            rep.stage(&format!("讀取尋訪紀錄（{t}）：第 {page} 頁"));
            api.pace()?;
            let d = api.get(&format!("/api/game/gachas?key=ark&index={page}&size={PAGE_SIZE}&type={enc}"))?;
            let rows = d["rows"].as_array().cloned().unwrap_or_default();
            let count = d["count"].as_u64().unwrap_or(0) as usize;
            let empty = rows.is_empty();
            list.extend(rows);
            if empty || list.len() >= count {
                break;
            }
            if page == MAX_PAGES {
                return Err("帳號中心分頁超過上限，已中止".into());
            }
        }
        let rows = to_rows(&uid, &list)?;
        total += store.insert_sync_rows(acc.id, GAME_ARKNIGHTS_YOSTAR, &rows, "api")?;
        rep.added(total);
    }
    store.touch_sync(acc.id)?;
    Ok(total)
}

/// 剛登入：確認角色、建立（或找到）帳號、保存 cookie，接著同步。回傳 (帳號 ID, 新增筆數)。
pub fn login_and_sync(store: &Store, server: Server, api: &Api, rep: &dyn Reporter) -> Result<(i64, i64), String> {
    rep.stage("確認登入狀態…");
    let (uid, nick) = api.identify()?;
    let id = store.ensure_server_account(GAME_ARKNIGHTS_YOSTAR, server.code, &uid)?;
    store.set_token(id, &api.cookie)?;
    let acc = store.account(id)?;
    if acc.nickname.is_empty() && !nick.is_empty() {
        let _ = store.set_nickname(id, &nick);
    }
    // 剛確認過角色，不再重問一次
    let n = fetch_all(store, &store.account(id)?, api, rep)?;
    Ok((id, n))
}

/// 用已保存的 cookie 更新。
pub fn sync_saved(store: &Store, acc: &Account, base: Option<&str>, sleeper: &dyn Sleeper, rep: &dyn Reporter) -> Result<i64, String> {
    if !acc.has_token {
        return Err("這個帳號沒有保存登入，請按「登入」重新登入一次".into());
    }
    let sv = server(&acc.provider).ok_or("不認得這個帳號的伺服器")?;
    let cookie = store.account_token(acc)?;
    let api = Api { client: http::client(), base: base.unwrap_or(sv.base).to_string(), lang: sv.lang, cookie, sleeper, gap: Duration::from_millis(300) };
    rep.stage(&format!("向 Yostar 帳號中心（{}）讀取…", sv.label));
    let r = sync(store, acc, &api, rep);
    if matches!(&r, Err(e) if e == EXPIRED) {
        // 過期的 cookie 沒有用了：清掉，介面會改成請使用者重新登入
        let _ = store.clear_token(acc.id);
    }
    r
}

pub fn label_of(acc: &Account) -> String {
    server(&acc.provider).map(|s| s.label.to_string()).unwrap_or_else(|| pool_type_name(GAME_ARKNIGHTS_YOSTAR, &acc.provider))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::temp_store;
    use crate::http::testserver;
    use crate::jobs::NullReporter;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct NoSleep;
    impl Sleeper for NoSleep {
        fn sleep(&self, _: Duration) -> bool {
            true
        }
    }

    const COOKIE: &str = "YSSID=SESSION-secret-1; YSSID.sig=SIG-secret-2";

    fn api(base: &str) -> Api<'static> {
        Api { client: http::client(), base: base.into(), lang: "ja", cookie: COOKIE.into(), sleeper: &NoSleep, gap: Duration::ZERO }
    }

    fn it(at: i64, name: &str, rarity: i64, pool: &str) -> Value {
        json!({"at": at, "atStr": "2026-12-20 12:00:00", "charId": format!("char_{name}"), "charName": name, "rarity": rarity, "isNew": false, "poolId": pool, "poolName": "テスト"})
    }

    fn mock(hits429: Arc<AtomicUsize>) -> testserver::Server {
        testserver::start(move |r| {
            let has = |h: &str, v: &str| r.headers.iter().any(|(k, x)| k.eq_ignore_ascii_case(h) && x.contains(v));
            if !has("cookie", "YSSID=SESSION-secret-1") || !has("lang", "ja") {
                return (200, vec![], json!({"code": 100131, "message": "not login"}).to_string());
            }
            let ok = |d: Value| (200, vec![], json!({"code": 0, "data": d}).to_string());
            let p = r.path.as_str();
            if p == "/api/user/game-list" {
                return ok(json!([{"key": "blhx"}, {"key": "ark", "playerInfo": {"uid": "87654321", "nickname": "Doctor"}}]));
            }
            if p == "/api/game/gacha-types?key=ark" {
                return ok(json!({"types": ["限定", "通常"]}));
            }
            if p.starts_with("/api/game/gachas?") {
                // 第一次讀第一頁先回 429，要能重試
                if p.contains("index=1&") && p.contains(&url::form_urlencoded::byte_serialize("限定".as_bytes()).collect::<String>()) && hits429.fetch_add(1, Ordering::SeqCst) == 0 {
                    return (429, vec![], "{}".into());
                }
                if p.contains("type=%E9%99%90%E5%AE%9A") {
                    // 十連跨頁：同一個 at 的三筆分在兩頁
                    if p.contains("index=1&") {
                        return ok(json!({"count": 4, "rows": [it(1_766_000_100, "Exusiai", 5, "LIMITED_40_0_1"), it(1_766_000_000, "Fang", 2, "LIMITED_40_0_1")]}));
                    }
                    return ok(json!({"count": 4, "rows": [it(1_766_000_000, "Texas", 4, "LIMITED_40_0_1"), it(1_766_000_000, "Ansel", 2, "LIMITED_40_0_1")]}));
                }
                return ok(json!({"count": 1, "rows": [json!({"at": 1_765_000_000, "atStr": "x", "charId": "char_amiya", "charName": "アーミヤ", "star": "5星", "poolId": "SINGLE_1_0_1"})]}));
            }
            (404, vec![], "{}".into())
        })
    }

    #[test]
    fn login_sync_dedup_and_ids() {
        let hits = Arc::new(AtomicUsize::new(0));
        let srv = mock(hits.clone());
        let (_d, s) = temp_store();
        let (id, n) = login_and_sync(&s, server("jp").unwrap(), &api(&srv.base), &NullReporter::default()).unwrap();
        assert_eq!(n, 5);
        assert!(hits.load(Ordering::SeqCst) >= 2, "429 後重試");
        let acc = s.account(id).unwrap();
        assert_eq!((acc.provider.as_str(), acc.uid.as_str(), acc.nickname.as_str(), acc.has_token), ("jp", "87654321", "Doctor", true));
        let recs = s.pulls(id, "").unwrap();
        // 同一時間的三筆：官方順序 Fang、Texas、Ansel（新到舊）→ Ansel 是最早的，編 0
        let rid = |n: &str| recs.iter().find(|r| r.item_name == n).unwrap().seq_id.clone();
        assert_eq!((rid("Ansel"), rid("Texas"), rid("Fang")), ("1766000000000-0".into(), "1766000000000-1".into(), "1766000000000-2".into()));
        let ex = recs.iter().find(|r| r.item_name == "Exusiai").unwrap();
        assert_eq!((ex.tier, ex.rarity, ex.pool_type.as_str(), ex.time_ms), (3, 6, "limited", 1_766_000_100_000));
        let ami = recs.iter().find(|r| r.item_name == "アーミヤ").unwrap();
        assert_eq!((ami.rarity, ami.pool_type.as_str()), (5, "standard"), "沒有 rarity 時讀 star");
        // 依時間排序：舊的在前
        let order: Vec<&str> = recs.iter().filter(|r| r.pool_type == "limited").map(|r| r.item_name.as_str()).collect();
        assert_eq!(order, vec!["Ansel", "Texas", "Fang", "Exusiai"]);
        // 再更新一次不會重複
        assert_eq!(sync(&s, &s.account(id).unwrap(), &api(&srv.base), &NullReporter::default()).unwrap(), 0);
        // 日服與韓服同一個 uid 也是兩個帳號，不混算
        let kr = s.ensure_server_account(GAME_ARKNIGHTS_YOSTAR, "kr", "87654321").unwrap();
        assert_ne!(kr, id);
        assert_eq!(s.ensure_server_account(GAME_ARKNIGHTS_YOSTAR, "jp", "87654321").unwrap(), id);
        // 資料庫裡沒有 cookie 原文（只有 DPAPI 加密後的 credential_enc）
        let raw: String = s.conn().query_row("SELECT group_concat(raw_json) || group_concat(extra_json) FROM records", [], |r| r.get(0)).unwrap();
        assert!(!raw.contains("secret"));
        assert_eq!(s.account_token(&s.account(id).unwrap()).unwrap(), COOKIE);
    }

    #[test]
    fn time_and_id_do_not_depend_on_timezone() {
        // at 是 UTC 秒；atStr 是伺服器當地時間字串，只保留顯示，不參與編號與排序
        let a = to_rows("1", &[json!({"at": "1766000000", "atStr": "2026-12-18 04:33:20", "rarity": 5, "poolId": "NORM_1"})]).unwrap();
        let b = to_rows("1", &[json!({"at": 1766000000000i64, "atStr": "2026-12-17 19:33:20", "rarity": 5, "poolId": "NORM_1"})]).unwrap();
        assert_eq!((a[0].record_id.as_str(), a[0].time_ms), ("1766000000000-0", 1_766_000_000_000));
        assert_eq!(a[0].record_id, b[0].record_id, "秒與毫秒、不同時區的字串都得到同一個編號");
        assert!(to_rows("1", &[json!({"at": 1, "poolId": "x"})]).is_err(), "沒有稀有度要報錯，不猜");
    }

    #[test]
    fn expired_session_and_redaction() {
        let srv = testserver::start(|r| {
            if r.path == "/api/user/game-list" {
                return (200, vec![], json!({"code": 400214, "message": "expired"}).to_string());
            }
            (500, vec![], format!("boom {}", r.headers.iter().map(|(_, v)| v.as_str()).collect::<String>()))
        });
        let (_d, s) = temp_store();
        let e = login_and_sync(&s, server("en").unwrap(), &api(&srv.base), &NullReporter::default()).unwrap_err();
        assert_eq!(e, EXPIRED);
        assert!(s.accounts().unwrap().is_empty(), "失效時不建立帳號");
        // 保存的 cookie 過期：清掉，請使用者重新登入
        let id = s.ensure_server_account(GAME_ARKNIGHTS_YOSTAR, "jp", "1").unwrap();
        s.set_token(id, COOKIE).unwrap();
        let acc = s.account(id).unwrap();
        let e = sync_saved(&s, &acc, Some(&srv.base), &NoSleep, &NullReporter::default()).unwrap_err();
        assert_eq!(e, EXPIRED);
        assert!(!s.account(id).unwrap().has_token);
        // 錯誤訊息裡不會出現 cookie
        let srv2 = testserver::start(|_| (200, vec![], json!({"code": 7, "message": "bad SESSION-secret-1 / SIG-secret-2"}).to_string()));
        let e = api(&srv2.base).get("/api/user/game-list").unwrap_err();
        assert!(!e.contains("secret"), "{e}");
    }

    #[test]
    fn navigation_whitelist() {
        let u = |s: &str| url::Url::parse(s).unwrap();
        let b = SERVERS[0].base;
        assert!(navigation_allowed(b, &u("https://account.yostar.co.jp/login?x=1")));
        assert!(!navigation_allowed(b, &u("http://account.yostar.co.jp/")), "只能 https");
        assert!(!navigation_allowed(b, &u("https://account.yostar.co.jp.evil.example/")));
        assert!(!navigation_allowed(b, &u("https://accounts.google.com/o/oauth2")));
        assert!(!navigation_allowed(b, &u("https://account.yo-star.com/")), "日服視窗不能跑到國際服");
        assert!(navigation_allowed(b, &u("about:blank")));
        assert!(looks_logged_in(b, &u("https://account.yostar.co.jp/user")));
        assert!(looks_logged_in(b, &u("https://account.yostar.co.jp/user/game")));
        assert!(!looks_logged_in(b, &u("https://account.yostar.co.jp/login")));
        assert!(!looks_logged_in(b, &u("https://account.yostar.co.jp/userx")));
        assert_eq!(classify("LIMITED_40_0_1"), "limited");
        assert_eq!(classify("CLASSIC_ATTAIN_1"), "other");
        assert_eq!(classify("FESCLASSIC_3"), "classic");
        assert_eq!(classify("BOOT_0_1_1"), "other");
        assert_eq!(classify("weird"), "other");
        assert_eq!(cookie_header(&[("YSSID".into(), "a1".into()), ("bad;name".into(), "x".into()), ("k".into(), "v;inj".into())]), "YSSID=a1");
    }
}
