//! 絕區零與崩壞：星穹鐵道的原生同步：從遊戲 webCaches 磁碟快取找出抽卡紀錄網址，
//! 以 end_id 分頁呼叫 getGachaLog 增量同步。
//!
//! 移植自 HoYo.Gacha（MIT / Apache-2.0，提交 f4ba50817a098eec6295a0ed2c4006f9e4b6017f；經 Go 版轉寫，見 THIRD_PARTY.md）。
//! 安全規則：快取內容不可信，只接受 https 且主機在 .mihoyo.com / .hoyoverse.com 的網址；實際請求主機來自內建端點表，
//! 只取網址參數；authkey 只在記憶體，不寫入資料庫、紀錄或錯誤訊息；只增量新增，不刪除或修改本機紀錄。

use crate::db::{Account, Store};
use crate::diskcache::list_cache_keys;
use crate::games::{game_of, pool_type_name, GAME_HSR, GAME_ZZZ};
use crate::http::{self, do_request, HttpError, Sleeper};
use crate::jobs::Reporter;
use crate::record::ImportRow;
use regex::Regex;
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

pub const ERR_AUTHKEY_EXPIRED: &str = "抽卡紀錄網址已過期，請在遊戲內開啟一次抽卡紀錄頁後重試";
pub const ERR_UID_MISMATCH: &str = "抽卡紀錄網址對應的 uid 與此帳號不符，已中止且未寫入任何資料；請確認遊戲內登入的是這個帳號";

const PAGE_SIZE: usize = 20;
const MAX_PAGES: usize = 5000;
const MAX_TRY_URLS: usize = 5;
const MAX_CACHE_URLS: usize = 200;

/// 端點：base_override 只供測試。
pub fn endpoint(game: &str, zone: &str, ld: bool, base_override: Option<&str>) -> Option<String> {
    let host = match (game, zone) {
        (GAME_HSR, "cn") => "public-operation-hkrpg.mihoyo.com",
        (GAME_HSR, "global") => "public-operation-hkrpg-sg.hoyoverse.com",
        (GAME_ZZZ, "cn") => "public-operation-nap.mihoyo.com",
        (GAME_ZZZ, "global") => "public-operation-nap-sg.hoyoverse.com",
        _ => return None,
    };
    if ld && game != GAME_HSR {
        return None;
    }
    let path = if game == GAME_HSR {
        if ld {
            "/common/hkrpg_gacha_record/api/getLdGachaLog"
        } else {
            "/common/hkrpg_gacha_record/api/getGachaLog"
        }
    } else {
        "/common/gacha_record/api/getGachaLog"
    };
    let base = match base_override {
        Some(b) => b.trim_end_matches('/').to_string(),
        None => format!("https://{host}"),
    };
    Some(base + path)
}

#[derive(Clone, Debug, Default)]
pub struct HoyoUrl {
    pub authkey: String,
    pub sign_type: String,
    pub authkey_ver: String,
    pub game_biz: String,
    pub region: String,
    pub lang: String,
    pub gacha_type: String,
    pub init_type: String,
    pub zone: String,
    pub created: i64,
}

fn host_allowed(host: &str) -> bool {
    let h = host.to_lowercase();
    [".mihoyo.com", ".hoyoverse.com"].iter().any(|suf| h.ends_with(suf) && h.len() > suf.len() && !h.starts_with('.'))
}

fn re_safe() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[A-Za-z0-9_.\-]{1,64}$").unwrap())
}
fn re_num() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[0-9]{1,6}$").unwrap())
}

/// 驗證快取 key 是否為該遊戲的 webview 抽卡網址；不合格回傳 None（直接丟棄）。
pub fn parse_hoyo_url(game: &str, raw: &str, created: i64) -> Option<HoyoUrl> {
    let raw = match raw.find("http") {
        Some(i) => &raw[i..],
        None => raw,
    };
    if !raw.starts_with("https://") {
        return None;
    }
    let u = url::Url::parse(raw).ok()?;
    if u.scheme() != "https" || !u.username().is_empty() || u.password().is_some() || !host_allowed(u.host_str()?) {
        return None;
    }
    let q: std::collections::HashMap<String, String> = u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).fold(Default::default(), |mut m, (k, v)| {
        m.entry(k).or_insert(v);
        m
    });
    let get = |k: &str| q.get(k).cloned().unwrap_or_default();
    if get("auth_appid") != "webview_gacha" {
        return None;
    }
    let mut z = HoyoUrl { authkey: get("authkey"), ..Default::default() };
    if z.authkey.is_empty() || z.authkey.len() > 4096 {
        return None;
    }
    z.sign_type = get("sign_type");
    z.authkey_ver = get("authkey_ver");
    z.game_biz = get("game_biz");
    z.region = get("region");
    z.lang = get("lang");
    for v in [&z.sign_type, &z.authkey_ver, &z.game_biz, &z.region, &z.lang] {
        if !re_safe().is_match(v) {
            return None;
        }
    }
    let (prefix, type_name, init_name) = match game {
        GAME_HSR => ("hkrpg_", "gacha_type", "default_gacha_type"),
        GAME_ZZZ => ("nap_", "real_gacha_type", "init_log_gacha_base_type"),
        _ => return None,
    };
    let zone = z.game_biz.strip_prefix(prefix)?;
    z.zone = match zone {
        "cn" => "cn".into(),
        "global" => "global".into(),
        _ => return None,
    };
    let t = get(type_name);
    if re_num().is_match(&t) {
        z.gacha_type = t;
    }
    let i = get(init_name);
    if re_num().is_match(&i) {
        z.init_type = i;
    }
    z.created = created;
    Some(z)
}

fn latest_web_caches(web: &Path) -> Result<PathBuf, String> {
    let rd = std::fs::read_dir(web).map_err(|_| "無法讀取 webCaches 資料夾".to_string())?;
    let re = Regex::new(r"^(\d+)\.(\d+)\.(\d+)(?:\.(\d+))?$").unwrap();
    let mut vs: Vec<([i64; 4], String)> = vec![];
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !e.path().is_dir() {
            continue;
        }
        let Some(m) = re.captures(&name) else { continue };
        let mut n = [-1i64; 4];
        let mut ok = true;
        for i in 1..=4 {
            if let Some(x) = m.get(i) {
                match x.as_str().parse::<i64>() {
                    Ok(v) if v <= 65535 => n[i - 1] = v,
                    _ => ok = false,
                }
            }
        }
        if ok {
            vs.push((n, name));
        }
    }
    vs.sort_by_key(|a| a.0);
    let last = vs.last().ok_or("webCaches 底下找不到有效的版本資料夾")?;
    Ok(web.join(&last.1).join("Cache").join("Cache_Data"))
}

/// 接受遊戲的 *_Data、遊戲根目錄、webCaches 或 Cache_Data 本身。
pub fn resolve_cache_dir(folder: &Path) -> Result<PathBuf, String> {
    if !folder.is_dir() {
        return Err(format!("找不到遊戲資料夾：{}", folder.display()));
    }
    if folder.join("index").is_file() {
        return Ok(folder.to_path_buf());
    }
    let mut cands = vec![folder.join("webCaches")];
    if folder.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("webCaches")).unwrap_or(false) {
        cands.insert(0, folder.to_path_buf());
    }
    if let Ok(rd) = std::fs::read_dir(folder) {
        for e in rd.flatten() {
            if e.path().is_dir() && e.file_name().to_string_lossy().to_lowercase().ends_with("_data") {
                cands.push(e.path().join("webCaches"));
            }
        }
    }
    for c in cands {
        if c.is_dir() {
            return latest_web_caches(&c);
        }
    }
    Err(format!("在 {} 底下找不到 webCaches，請確認填的是遊戲的 *_Data 資料夾", folder.display()))
}

pub fn find_urls(game: &str, folder: &Path) -> Result<Vec<HoyoUrl>, String> {
    let dir = resolve_cache_dir(folder)?;
    let keys = list_cache_keys(&dir, true).map_err(|e| format!("讀取遊戲快取失敗：{e}"))?;
    let mut out: Vec<HoyoUrl> = keys.iter().filter_map(|k| parse_hoyo_url(game, &k.key, k.timestamp)).collect();
    out.sort_by(|a, b| b.created.cmp(&a.created));
    out.truncate(MAX_CACHE_URLS);
    Ok(out)
}

/// 讀 Unity 的 Player.log 找出遊戲的 *_Data 資料夾。
pub fn locate_data_folder(game: &str, local_low: &Path) -> Result<PathBuf, String> {
    let (keyword, bin) = match game {
        GAME_HSR => ("StarRail_Data", "StarRail.exe"),
        GAME_ZZZ => ("ZenlessZoneZero_Data", "ZenlessZoneZero.exe"),
        _ => return Err("此遊戲不支援定位資料夾".into()),
    };
    let mut logs = vec![];
    for company in ["miHoYo", "Cognosphere"] {
        let Ok(rd) = std::fs::read_dir(local_low.join(company)) else { continue };
        for e in rd.flatten() {
            if !e.path().is_dir() {
                continue;
            }
            for name in ["Player.log", "Player-prev.log"] {
                let p = e.path().join(name);
                if p.is_file() {
                    logs.push(p);
                }
            }
        }
    }
    if logs.is_empty() {
        return Err("找不到遊戲的 Player.log".into());
    }
    for lp in logs {
        let Ok(text) = std::fs::read(&lp) else { continue };
        let text = String::from_utf8_lossy(&text);
        for line in text.lines() {
            let Some(pos) = line.find(keyword) else { continue };
            let end = pos + keyword.len();
            let Some(colon) = line[..end].rfind(':') else { continue };
            if colon < 1 {
                continue;
            }
            let start = line[..colon].char_indices().last().map(|(i, _)| i).unwrap_or(0);
            let cand = PathBuf::from(line[start..end].replace('/', "\\"));
            if cand.parent().map(|p| p.join(bin).is_file()).unwrap_or(false) {
                return Ok(cand);
            }
        }
    }
    Err("Player.log 中沒有這款遊戲的安裝位置".into())
}

fn classify(status: u16, body: &[u8]) -> Result<(), HttpError> {
    if status >= 500 {
        return Err(HttpError::Retry(format!("HTTP {status}")));
    }
    let v: Value = serde_json::from_slice(body).map_err(|_| HttpError::Permanent(format!("伺服器回應格式錯誤（HTTP {status}）")))?;
    let code = v["retcode"].as_i64().unwrap_or(0);
    if code == 0 {
        return Ok(());
    }
    let m = v["message"].as_str().unwrap_or("").to_lowercase();
    if code == -101 || m.contains("authkey") || m.contains("auth key") {
        return Err(HttpError::Permanent(ERR_AUTHKEY_EXPIRED.into()));
    }
    if code == -110 || m.contains("frequently") {
        return Err(HttpError::TooFrequent);
    }
    Err(HttpError::Permanent(format!("伺服器回應錯誤（retcode {code}）：{}", v["message"].as_str().unwrap_or(""))))
}

/// 依 region 推測紀錄時區（UTC 偏移秒）：美服 -5、歐服 +1，其餘 +8。
pub fn region_offset(region: &str) -> i32 {
    let r = region.to_lowercase();
    if r.contains("usa") || r.ends_with("_us") {
        -5 * 3600
    } else if r.contains("eur") || r.ends_with("_eu") {
        3600
    } else {
        8 * 3600
    }
}

fn flex(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

pub fn to_import_row(game: &str, uid: &str, it: &Value, raw: &str, offset: i32) -> Result<ImportRow, String> {
    let id = flex(&it["id"]);
    let rank: i32 = flex(&it["rank_type"]).parse().map_err(|_| format!("紀錄 {id} 的 rank_type 不是整數"))?;
    let cnt_s = flex(&it["count"]);
    let count: i32 = if cnt_s.is_empty() { 1 } else { cnt_s.parse().map_err(|_| format!("紀錄 {id} 的 count 不是整數"))? };
    let t = flex(&it["time"]);
    let (mut time_raw, mut ms) = (t.clone(), 0i64);
    if !t.is_empty() {
        let nd = chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%d %H:%M:%S").map_err(|_| format!("紀錄 {id} 的 time 格式錯誤"))?;
        let tz = chrono::FixedOffset::east_opt(offset).unwrap();
        let dt = nd.and_local_timezone(tz).single().ok_or_else(|| format!("紀錄 {id} 的 time 格式錯誤"))?;
        ms = dt.timestamp_millis();
        time_raw = dt.to_rfc3339(); // 與 HoYo.Gacha 匯入的格式一致
    }
    Ok(ImportRow {
        game: game.into(),
        uid: uid.into(),
        native_type: flex(&it["gacha_type"]),
        pool_id: flex(&it["gacha_id"]),
        record_id: id,
        item_id: flex(&it["item_id"]),
        name: flex(&it["name"]),
        item_type: flex(&it["item_type"]),
        lang: flex(&it["lang"]),
        time_raw,
        time_ms: ms,
        rank,
        count,
        raw: raw.into(),
    })
}

pub struct FetchOut {
    pub rows: Vec<ImportRow>,
    pub seen: bool,
}

/// 抓一個 gacha_type；遇到本機已有的 id 就停。uid 不符時回傳 ERR_UID_MISMATCH 且不回傳任何列。
#[allow(clippy::too_many_arguments)]
pub fn fetch_type(client: &reqwest::blocking::Client, game: &str, u: &HoyoUrl, uid: &str, ld: bool, gacha_type: &str, known: &HashSet<String>, rep: &dyn Reporter, label: &str, total: i64, sleeper: &dyn Sleeper, base: Option<&str>) -> (FetchOut, Result<(), String>) {
    let mut out = FetchOut { rows: vec![], seen: false };
    let Some(ep) = endpoint(game, &u.zone, ld, base) else { return (out, Err("此遊戲或伺服器不支援這個抽卡 API".into())) };
    let (type_name, init_name) = if game == GAME_ZZZ { ("real_gacha_type", "init_log_gacha_base_type") } else { ("gacha_type", "default_gacha_type") };
    let offset = region_offset(&u.region);
    let mut end_id = "0".to_string();
    let mut page = 0;
    loop {
        if rep.cancelled() {
            return (out, Err("已取消".into()));
        }
        if page > 1 && page % 5 == 0 && !sleeper.sleep(Duration::from_millis(500)) {
            return (out, Err("已取消".into()));
        }
        page += 1;
        if page > MAX_PAGES {
            return (out, Err("分頁數超過上限，已中止".into()));
        }
        rep.stage(&format!("同步 {label}：第 {page} 頁（已新增 {total} 筆）"));
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        ser.append_pair("sign_type", &u.sign_type)
            .append_pair("authkey_ver", &u.authkey_ver)
            .append_pair("authkey", &u.authkey)
            .append_pair("game_biz", &u.game_biz)
            .append_pair("region", &u.region)
            .append_pair("lang", &u.lang)
            .append_pair("auth_appid", "webview_gacha")
            .append_pair(type_name, gacha_type);
        if !u.init_type.is_empty() {
            ser.append_pair(init_name, &u.init_type);
        }
        ser.append_pair("end_id", &end_id).append_pair("size", &PAGE_SIZE.to_string());
        let full = format!("{ep}?{}", ser.finish());
        let body = match do_request(client, &|c| c.get(&full).header("Accept", "application/json"), &classify, &[&u.authkey], sleeper) {
            Ok((_, b)) => b,
            Err(e) => return (out, Err(e.message())),
        };
        let v: Value = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => return (out, Err("伺服器回應格式錯誤".into())),
        };
        let list = v["data"]["list"].as_array().cloned().unwrap_or_default();
        if list.is_empty() {
            return (out, Ok(()));
        }
        let mut last = String::new();
        for it in &list {
            let id = flex(&it["id"]);
            if id.is_empty() {
                return (out, Err("伺服器回傳的紀錄缺少 id".into()));
            }
            if flex(&it["uid"]) != uid {
                return (FetchOut { rows: vec![], seen: out.seen }, Err(ERR_UID_MISMATCH.into()));
            }
            out.seen = true;
            last = id.clone();
            if known.contains(&id) {
                return (out, Ok(()));
            }
            match to_import_row(game, uid, it, &http::redact(&it.to_string(), &[&u.authkey]), offset) {
                Ok(r) => out.rows.push(r),
                Err(e) => return (out, Err(e)),
            }
        }
        if last == end_id {
            return (out, Err("伺服器分頁沒有前進，已中止".into()));
        }
        end_id = last;
    }
}

pub fn hoyo_types(game: &str) -> Vec<&'static str> {
    let Some(g) = game_of(game) else { return vec![] };
    let mut v: Vec<_> = g.categories.iter().collect();
    v.sort_by(|a, b| a.order.cmp(&b.order).then(a.native.cmp(b.native)));
    v.into_iter().map(|c| c.native).collect()
}

fn is_ld(game: &str, nt: &str) -> bool {
    game == GAME_HSR && (nt == "21" || nt == "22")
}

pub struct HoyoEnv<'a> {
    pub client: reqwest::blocking::Client,
    pub sleeper: &'a dyn Sleeper,
    pub base: Option<String>,
    pub local_low: PathBuf,
}

fn sync_one_url(store: &Store, acc: &Account, uid: &str, u: &HoyoUrl, env: &HoyoEnv, rep: &dyn Reporter) -> (i64, bool, Result<(), String>) {
    let game = acc.game.as_str();
    let (mut total, mut verified) = (0i64, false);
    for nt in hoyo_types(game) {
        let label = pool_type_name(game, nt);
        let known = match store.known_seqs(acc.id, nt) {
            Ok(k) => k,
            Err(e) => return (total, verified, Err(e)),
        };
        let (out, ferr) = fetch_type(&env.client, game, u, uid, is_ld(game, nt), nt, &known, rep, &label, total, env.sleeper, env.base.as_deref());
        if out.seen {
            verified = true;
        }
        if matches!(&ferr, Err(e) if e == ERR_UID_MISMATCH) {
            return (total, verified, ferr);
        }
        match store.insert_sync_rows(acc.id, game, &out.rows, "api") {
            Ok(n) => total += n,
            Err(e) => return (total, verified, Err(e)),
        }
        rep.added(total);
        match ferr {
            Err(e) if e == ERR_AUTHKEY_EXPIRED || e == "已取消" => return (total, verified, Err(e)),
            // 連線本身失敗（離線、伺服器斷線）：其他卡池也一樣會失敗，直接停下來說明原因
            Err(e) if http::is_transport_error(&e) => return (total, verified, Err(e)),
            Err(e) => rep.warn(&format!("{label} 同步失敗：{e}")),
            Ok(()) => {}
        }
    }
    (total, verified, Ok(()))
}

/// 決定遊戲資料夾：有帶就存；沒帶用已存值；再沒有就由 Player.log 定位。
pub fn resolve_folder(store: &Store, acc: &Account, given: &str, local_low: &Path) -> Result<PathBuf, String> {
    let given = given.trim().trim_matches('"');
    if !given.is_empty() {
        let p = PathBuf::from(given);
        if !p.is_dir() {
            return Err(format!("找不到遊戲資料夾：{given}"));
        }
        store.set_account_extra(acc.id, "dataFolder", given)?;
        return Ok(p);
    }
    let saved = store.account_extra(acc.id, "dataFolder")?;
    if !saved.is_empty() {
        return Ok(PathBuf::from(saved));
    }
    locate_data_folder(&acc.game, local_low).map_err(|e| format!("無法自動找到遊戲資料夾（{e}），請在同步時填入遊戲的 *_Data 資料夾，例如 …\\StarRail_Data"))
}

pub fn sync(store: &Store, acc: &Account, folder: &str, env: &HoyoEnv, rep: &dyn Reporter) -> Result<i64, String> {
    let uid = if acc.uid.trim().is_empty() { acc.role_id.trim() } else { acc.uid.trim() };
    if uid.is_empty() {
        return Err("此帳號沒有 uid，無法驗證抽卡紀錄".into());
    }
    rep.stage("尋找遊戲資料夾…");
    let folder = resolve_folder(store, acc, folder, &env.local_low)?;
    rep.stage("讀取遊戲快取…");
    let mut urls = find_urls(&acc.game, &folder)?;
    if urls.is_empty() {
        return Err("遊戲快取裡找不到抽卡紀錄網址，請在遊戲內開啟一次抽卡紀錄頁後重試".into());
    }
    urls.truncate(MAX_TRY_URLS);
    let (mut expired, mut empty) = (false, false);
    for u in &urls {
        let (total, verified, res) = sync_one_url(store, acc, uid, u, env, rep);
        match res {
            Err(e) if e == ERR_AUTHKEY_EXPIRED && !verified => {
                expired = true;
                continue;
            }
            Err(e) => return if total > 0 { Err(format!("{e}（已先寫入 {total} 筆）")) } else { Err(e) },
            Ok(()) if !verified => {
                empty = true;
                continue;
            }
            Ok(()) => {
                store.touch_sync(acc.id)?;
                return Ok(total);
            }
        }
    }
    if expired {
        return Err(ERR_AUTHKEY_EXPIRED.into());
    }
    if empty {
        return Err("快取中的抽卡網址都沒有回傳紀錄，無法確認帳號；請在遊戲內開啟一次抽卡紀錄頁後重試".into());
    }
    Err(ERR_AUTHKEY_EXPIRED.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::temp_store;
    use crate::http::testserver;
    use crate::jobs::NullReporter;

    struct NoSleep;
    impl Sleeper for NoSleep {
        fn sleep(&self, _: Duration) -> bool {
            true
        }
    }

    const URL: &str = "1/0/https://public-operation-hkrpg-sg.hoyoverse.com/common/gacha_record/index.html?authkey_ver=1&sign_type=2&auth_appid=webview_gacha&authkey=AK%2Bsecret%3D&game_biz=hkrpg_global&region=prod_official_asia&lang=zh-tw&default_gacha_type=11";

    #[test]
    fn url_whitelist() {
        assert!(parse_hoyo_url(GAME_HSR, URL, 5).is_some());
        let u = parse_hoyo_url(GAME_HSR, URL, 5).unwrap();
        assert_eq!(u.authkey, "AK+secret=");
        assert_eq!(u.zone, "global");
        assert!(parse_hoyo_url(GAME_ZZZ, URL, 5).is_none(), "game_biz 不符");
        assert!(parse_hoyo_url(GAME_HSR, &URL.replace("hoyoverse.com", "evil.com"), 5).is_none());
        assert!(parse_hoyo_url(GAME_HSR, &URL.replace("https", "http"), 5).is_none());
        assert!(parse_hoyo_url(GAME_HSR, &URL.replace("webview_gacha", "x"), 5).is_none());
        assert!(parse_hoyo_url(GAME_HSR, &URL.replace("lang=zh-tw", "lang=<x>"), 5).is_none());
    }

    #[test]
    fn sync_from_synthetic_cache_and_mock_api() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("StarRail_Data").join("webCaches").join("2.3.0.0").join("Cache").join("Cache_Data");
        crate::diskcache::tests::synth_cache(&cache, &[(URL, (11_644_473_600u64 + 1_700_000_000) * 1_000_000)]);
        let srv = testserver::start(|r| {
            assert!(r.path.contains("authkey=AK%2Bsecret%3D"));
            let item = |id: &str, gt: &str, rank: &str| serde_json::json!({"uid": "800", "id": id, "gacha_type": gt, "gacha_id": "1", "item_id": "1102", "count": "1", "time": "2023-04-27 10:00:00", "name": "希兒", "item_type": "角色", "rank_type": rank, "lang": "zh-tw"});
            let list = if r.path.contains("gacha_type=11&") && r.path.contains("end_id=0") {
                vec![item("1002", "11", "5"), item("1001", "11", "4")]
            } else {
                vec![]
            };
            (200, vec![], serde_json::json!({"retcode": 0, "data": {"list": list}}).to_string())
        });
        let (_d, s) = temp_store();
        let row = ImportRow { game: GAME_HSR.into(), uid: "800".into(), native_type: "1".into(), record_id: "1".into(), name: "x".into(), rank: 3, count: 1, ..Default::default() };
        let mut res = crate::db::ImportResult::default();
        s.import_rows(&[row], "t", &mut res).unwrap();
        let acc = s.accounts().unwrap().remove(0);
        let env = HoyoEnv { client: http::client(), sleeper: &NoSleep, base: Some(srv.base.clone()), local_low: dir.path().into() };
        let rep = NullReporter::default();
        let n = sync(&s, &acc, &dir.path().join("StarRail_Data").to_string_lossy(), &env, &rep).unwrap();
        assert_eq!(n, 2);
        let recs = s.pulls(acc.id, "").unwrap();
        let five = recs.iter().find(|r| r.seq_id == "1002").unwrap();
        assert_eq!(five.tier, 3);
        assert_eq!(five.gacha_ts, "2023-04-27T10:00:00+08:00");
        // 已存資料夾；再同步不重複
        assert_eq!(sync(&s, &acc, "", &env, &rep).unwrap(), 0);
    }

    #[test]
    fn uid_mismatch_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("Cache_Data");
        crate::diskcache::tests::synth_cache(&cache, &[(URL, (11_644_473_600u64 + 1_700_000_000) * 1_000_000)]);
        let srv = testserver::start(|_| (200, vec![], serde_json::json!({"retcode": 0, "data": {"list": [{"uid": "999", "id": "1", "gacha_type": "11", "rank_type": "3", "time": "2023-04-27 10:00:00"}]}}).to_string()));
        let (_d, s) = temp_store();
        let mut res = crate::db::ImportResult::default();
        s.import_rows(&[ImportRow { game: GAME_HSR.into(), uid: "800".into(), native_type: "1".into(), record_id: "x".into(), rank: 3, count: 1, ..Default::default() }], "t", &mut res).unwrap();
        let acc = s.accounts().unwrap().remove(0);
        let env = HoyoEnv { client: http::client(), sleeper: &NoSleep, base: Some(srv.base.clone()), local_low: dir.path().into() };
        let e = sync(&s, &acc, &cache.to_string_lossy(), &env, &NullReporter::default()).unwrap_err();
        assert_eq!(e, ERR_UID_MISMATCH);
        assert_eq!(s.record_count().unwrap(), 1);
    }
}
