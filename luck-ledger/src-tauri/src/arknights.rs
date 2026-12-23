//! 明日方舟（國服）：鷹角通行證帳號 token → OAuth → 綁定的角色 → u8 token → 官網角色登入 → 依尋訪類別翻頁取紀錄。
//!
//! 授權鏈與終末地相同（共用 endfield::Hg）。官網紀錄介面的行為參考 AceDroidX/arknights-gacha-export 的 API.md
//! （該專案沒有授權條款，只參考公開行為說明，未使用其程式碼）。
//!
//! 安全：帳號 token 以 DPAPI 加密保存在本機（與終末地相同），u8 token 與 cookie 只在記憶體；
//! 只連 *.hypergryph.com；錯誤訊息遮蔽所有憑證；只新增紀錄，不刪除或修改。

use crate::db::{Account, Store};
use crate::endfield::{normalize_account_token, Endpoints, Hg};
use crate::games::{pool_type_name, GAME_ARKNIGHTS};
use crate::http::{self, clean_reqwest_err, redact, Sleeper, USER_AGENT};
use crate::jobs::Reporter;
use crate::record::ImportRow;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::Duration;

const PAGE_SIZE: usize = 10;
const MAX_PAGES: usize = 3000;
const PROVIDER: &str = "hypergryph";

/// 各服務的基底網址；測試換成本機模擬伺服器。
#[derive(Clone, Debug)]
pub struct AkEndpoints {
    pub hg: Endpoints,
    pub web: String,
}

impl AkEndpoints {
    pub fn official() -> AkEndpoints {
        AkEndpoints { hg: Endpoints::official(PROVIDER), web: "https://ak.hypergryph.com".into() }
    }
    pub fn mock(base: &str) -> AkEndpoints {
        let b = base.to_string();
        AkEndpoints { hg: Endpoints { gacha: b.clone(), as_: b.clone(), binding: b.clone(), u8: b.clone() }, web: b }
    }
}

/// 官網的一次登入工作階段。
struct Session<'a> {
    client: &'a reqwest::blocking::Client,
    web: String,
    account_token: String,
    role_token: String,
    cookie: String,
    sleeper: &'a dyn Sleeper,
}

impl Session<'_> {
    fn secrets(&self) -> [&str; 3] {
        [&self.account_token, &self.role_token, &self.cookie]
    }

    fn check(&self, status: u16, body: &[u8]) -> Result<Value, String> {
        let v: Value = serde_json::from_slice(body).map_err(|_| format!("官網回應無法解析（HTTP {status}）"))?;
        if v["code"].as_i64() != Some(0) {
            let msg = v["msg"].as_str().unwrap_or("");
            return Err(redact(&format!("官網回傳錯誤（HTTP {status} / {}）：{msg}", v["code"]), &self.secrets()));
        }
        Ok(v["data"].clone())
    }

    /// 送出並在 5xx／連線錯誤時退避重試（最多 5 次）。
    fn send(&self, build: &dyn Fn() -> reqwest::blocking::RequestBuilder) -> Result<(u16, Vec<u8>, Vec<String>), String> {
        let mut last = String::new();
        for attempt in 1..=http::MAX_ATTEMPTS {
            match build().send() {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let cookies = resp.headers().get_all("set-cookie").iter().filter_map(|h| h.to_str().ok().map(String::from)).collect();
                    let body = resp.bytes().map(|b| b.to_vec()).map_err(|e| clean_reqwest_err(&e, &self.secrets()))?;
                    if status < 500 && status != 429 {
                        return Ok((status, body, cookies));
                    }
                    last = format!("HTTP {status}");
                }
                Err(e) => last = clean_reqwest_err(&e, &self.secrets()),
            }
            if attempt < http::MAX_ATTEMPTS && !self.sleeper.sleep(http::backoff_delay(attempt)) {
                return Err("已取消".into());
            }
        }
        Err(last)
    }

    fn login(&mut self) -> Result<(), String> {
        let url = format!("{}/user/api/role/login", self.web);
        let body = json!({"token": self.role_token, "source_from": "", "share_type": "", "share_by": ""}).to_string();
        let (status, raw, cookies) = self.send(&|| self.client.post(&url).header("User-Agent", USER_AGENT).header("Content-Type", "application/json").body(body.clone()))?;
        self.check(status, &raw).map_err(|e| format!("登入明日方舟官網失敗：{e}"))?;
        for c in cookies {
            if let Some(v) = c.split(';').next().and_then(|kv| kv.strip_prefix("ak-user-center=")) {
                self.cookie = v.to_string();
            }
        }
        if self.cookie.is_empty() {
            return Err("登入明日方舟官網失敗：官網沒有回傳登入狀態".into());
        }
        Ok(())
    }

    fn get(&self, path_q: &str) -> Result<Value, String> {
        let url = format!("{}{path_q}", self.web);
        let cookie = format!("ak-user-center={}", self.cookie);
        let (status, raw, _) = self.send(&|| {
            self.client
                .get(&url)
                .header("User-Agent", USER_AGENT)
                .header("Accept", "application/json")
                .header("x-account-token", &self.account_token)
                .header("x-role-token", &self.role_token)
                .header("Cookie", &cookie)
        })?;
        self.check(status, &raw)
    }
}

fn flex(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// 官方一筆紀錄 → 通用列。rarity 0–5 存成星數 1–6；編號為「時間戳-十連內序號」。
pub fn to_row(uid: &str, category: &str, it: &Value) -> Result<ImportRow, String> {
    let ts = flex(&it["gachaTs"]);
    let pos = flex(&it["pos"]);
    if ts.is_empty() {
        return Err("官網回傳的紀錄缺少時間".into());
    }
    let rarity: i32 = flex(&it["rarity"]).parse().map_err(|_| "官網回傳的稀有度不是整數".to_string())?;
    let ms: i64 = ts.parse().unwrap_or(0);
    let raw = json!({"poolId": it["poolId"], "poolName": it["poolName"], "charId": it["charId"], "charName": it["charName"], "rarity": it["rarity"], "isNew": it["isNew"], "gachaTs": it["gachaTs"], "pos": it["pos"]});
    Ok(ImportRow {
        game: GAME_ARKNIGHTS.into(),
        uid: uid.into(),
        native_type: category.into(),
        pool_id: flex(&it["poolId"]),
        record_id: format!("{ts}-{}", if pos.is_empty() { "0" } else { &pos }),
        item_id: flex(&it["charId"]),
        name: flex(&it["charName"]),
        item_type: flex(&it["poolName"]),
        lang: "zh-cn".into(),
        time_raw: chrono::DateTime::from_timestamp_millis(ms).map(|d| d.with_timezone(&chrono::FixedOffset::east_opt(8 * 3600).unwrap()).to_rfc3339()).unwrap_or(ts.clone()),
        time_ms: ms,
        rank: rarity + 1,
        count: 1,
        raw: raw.to_string(),
    })
}

/// 以帳號 token 加入帳號：建立（或更新）每個綁定的角色，回傳帳號 ID。
pub fn login(store: &Store, raw_token: &str, ep: &AkEndpoints, sleeper: &dyn Sleeper) -> Result<Vec<i64>, String> {
    let tok = normalize_account_token(raw_token);
    if tok.is_empty() {
        return Err("請貼上帳號 token".into());
    }
    let hg = Hg { client: http::client(), ep: ep.hg.clone(), sleeper };
    let oauth = hg.grant_oauth(PROVIDER, &tok)?;
    let list = hg.binding_raw(&oauth, "arknights")?;
    let mut ids = vec![];
    for b in list {
        let uid = flex(&b["uid"]);
        if uid.is_empty() {
            continue;
        }
        let id = store.ensure_account(GAME_ARKNIGHTS, &uid)?;
        store.set_token(id, &tok)?;
        let nick = b["nickName"].as_str().unwrap_or("");
        let acc = store.account(id)?;
        if acc.nickname.is_empty() && !nick.is_empty() {
            let _ = store.set_nickname(id, nick);
        }
        ids.push(id);
    }
    if ids.is_empty() {
        return Err("這個鷹角帳號沒有綁定明日方舟角色".into());
    }
    Ok(ids)
}

/// 同步一個帳號，回傳新增筆數。逐類別寫入；某類別失敗時記警告、其餘照常。
pub fn sync(store: &Store, acc: &Account, ep: &AkEndpoints, rep: &dyn Reporter, sleeper: &dyn Sleeper) -> Result<i64, String> {
    if !acc.has_token {
        return Err("這個帳號沒有保存登入，請重新貼上帳號 token".into());
    }
    let uid = if acc.uid.is_empty() { acc.role_id.clone() } else { acc.uid.clone() };
    let tok = store.account_token(acc)?;
    let client = http::client();
    let hg = Hg { client: client.clone(), ep: ep.hg.clone(), sleeper };
    rep.stage("以帳號 token 換取授權…");
    let oauth = hg.grant_oauth(PROVIDER, &tok)?;
    let u8 = hg.u8_token_by_uid(&uid, &oauth)?;
    let mut s = Session { client: &client, web: ep.web.clone(), account_token: tok, role_token: u8, cookie: String::new(), sleeper };
    rep.stage("登入明日方舟官網…");
    s.login()?;
    let q = |pairs: &[(&str, &str)]| -> String {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in pairs {
            ser.append_pair(k, v);
        }
        ser.finish()
    };
    let cates = s.get(&format!("/user/api/inquiry/gacha/cate?{}", q(&[("uid", &uid)])))?;
    let cates: Vec<String> = cates.as_array().map(|a| a.iter().map(|c| flex(&c["id"])).filter(|c| !c.is_empty()).collect()).unwrap_or_default();
    let mut total = 0i64;
    for cat in cates {
        if rep.cancelled() {
            return Err("已取消".into());
        }
        let label = pool_type_name(GAME_ARKNIGHTS, &cat);
        let known: HashSet<String> = store.known_seqs(acc.id, &cat)?;
        let mut rows = vec![];
        let (mut pos, mut ts) = (String::new(), String::new());
        let mut err = None;
        for page in 1..=MAX_PAGES {
            if page > 1 && page % 5 == 0 && !sleeper.sleep(Duration::from_millis(500)) {
                return Err("已取消".into());
            }
            rep.stage(&format!("同步 {label}：第 {page} 頁（已新增 {total} 筆）"));
            let size = PAGE_SIZE.to_string();
            let mut pairs = vec![("uid", uid.as_str()), ("category", cat.as_str()), ("size", size.as_str())];
            if !ts.is_empty() {
                pairs.push(("pos", &pos));
                pairs.push(("gachaTs", &ts));
            }
            let d = match s.get(&format!("/user/api/inquiry/gacha/history?{}", q(&pairs))) {
                Ok(d) => d,
                Err(e) => {
                    err = Some(e);
                    break;
                }
            };
            let list = d["list"].as_array().cloned().unwrap_or_default();
            let mut stop = list.is_empty();
            for it in &list {
                let r = to_row(&uid, &cat, it)?;
                if known.contains(&r.record_id) {
                    stop = true;
                    break;
                }
                rows.push(r);
            }
            let (np, nt) = list.last().map(|l| (flex(&l["pos"]), flex(&l["gachaTs"]))).unwrap_or_default();
            if stop || !d["hasMore"].as_bool().unwrap_or(false) {
                break;
            }
            if np == pos && nt == ts {
                err = Some("官網分頁沒有前進，已中止".into());
                break;
            }
            (pos, ts) = (np, nt);
        }
        total += store.insert_sync_rows(acc.id, GAME_ARKNIGHTS, &rows, "api")?;
        rep.added(total);
        if let Some(e) = err {
            if http::is_transport_error(&e) {
                return Err(if total > 0 { format!("{e}（已先寫入 {total} 筆）") } else { e });
            }
            rep.warn(&format!("{label} 同步失敗：{e}"));
        }
    }
    store.touch_sync(acc.id)?;
    Ok(total)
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

    fn mock() -> testserver::Server {
        testserver::start(|r| {
            let ok = |d: Value| (200, vec![], json!({"status": 0, "code": 0, "msg": "", "data": d}).to_string());
            let p = r.path.as_str();
            if p.starts_with("/user/oauth2/v2/grant") {
                assert!(r.body.contains("ACCTOKEN-xyz"));
                return ok(json!({"token": "OAUTH-1"}));
            }
            if p.starts_with("/account/binding/v1/binding_list") {
                assert!(p.contains("appCode=arknights"));
                return ok(json!({"list": [{"appCode": "arknights", "bindingList": [{"uid": "12345678", "nickName": "博士#1234"}]}]}));
            }
            if p.starts_with("/account/binding/v1/u8_token_by_uid") {
                return ok(json!({"token": "U8-secret"}));
            }
            if p.starts_with("/user/api/role/login") {
                return (200, vec![("Set-Cookie".into(), "ak-user-center=COOKIE-secret; Path=/; HttpOnly".into())], json!({"code": 0, "msg": "", "data": {}}).to_string());
            }
            let has = |h: &str, v: &str| r.headers.iter().any(|(k, x)| k.eq_ignore_ascii_case(h) && x.contains(v));
            assert!(has("cookie", "ak-user-center=COOKIE-secret") && has("x-role-token", "U8-secret"), "要帶登入狀態");
            if p.starts_with("/user/api/inquiry/gacha/cate") {
                return ok(json!([{"id": "normal", "name": "标准寻访"}, {"id": "spring_fest", "name": "限定寻访\n春节"}]));
            }
            if p.starts_with("/user/api/inquiry/gacha/history") {
                let it = |ts: &str, pos: i64, rarity: i64, name: &str| json!({"poolId": "SINGLE_1", "poolName": "常驻标准寻访", "charId": "char_002_amiya", "charName": name, "rarity": rarity, "isNew": false, "gachaTs": ts, "pos": pos});
                if p.contains("category=normal") && !p.contains("gachaTs=") {
                    return ok(json!({"list": [it("1770697079082", 1, 5, "能天使"), it("1770697079082", 0, 2, "芬")], "hasMore": true}));
                }
                if p.contains("category=normal") {
                    assert!(p.contains("pos=0") && p.contains("gachaTs=1770697079082"));
                    return ok(json!({"list": [it("1770600000000", 0, 4, "德克萨斯")], "hasMore": false}));
                }
                return ok(json!({"list": [], "hasMore": false}));
            }
            (404, vec![], "{}".into())
        })
    }

    #[test]
    fn login_and_sync_against_mock() {
        let srv = mock();
        let (_d, s) = temp_store();
        let ep = AkEndpoints::mock(&srv.base);
        let ids = login(&s, " ACCTOKEN-xyz ", &ep, &NoSleep).unwrap();
        let acc = s.account(ids[0]).unwrap();
        assert!(acc.has_token && acc.uid == "12345678" && acc.nickname == "博士#1234");
        let n = sync(&s, &acc, &ep, &NullReporter::default(), &NoSleep).unwrap();
        assert_eq!(n, 3);
        let recs = s.pulls(acc.id, "").unwrap();
        let six = recs.iter().find(|r| r.item_name == "能天使").unwrap();
        assert_eq!((six.tier, six.rarity), (3, 6));
        assert_eq!(recs.iter().find(|r| r.item_name == "芬").unwrap().tier, 0, "3★");
        // 再更新：遇到已有的紀錄就停，不重複
        assert_eq!(sync(&s, &s.account(acc.id).unwrap(), &ep, &NullReporter::default(), &NoSleep).unwrap(), 0);
        // 資料庫裡沒有任何憑證原文
        let raw: String = s.conn().query_row("SELECT group_concat(raw_json) FROM records", [], |r| r.get(0)).unwrap();
        assert!(!raw.contains("secret") && !raw.contains("ACCTOKEN"));
    }

    #[test]
    fn errors_are_redacted() {
        let srv = testserver::start(|r| {
            if r.path.starts_with("/user/oauth2") {
                return (200, vec![], json!({"status": 3, "msg": "token ACCTOKEN-xyz invalid"}).to_string());
            }
            (404, vec![], "{}".into())
        });
        let (_d, s) = temp_store();
        let e = login(&s, "ACCTOKEN-xyz", &AkEndpoints::mock(&srv.base), &NoSleep).unwrap_err();
        assert!(!e.contains("ACCTOKEN-xyz"), "{e}");
    }
}
