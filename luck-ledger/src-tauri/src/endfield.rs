//! 終末地：鷹角通行證帳號 token → OAuth → 綁定角色 → u8 token → 抽卡紀錄（參考 bhaoo/endfield-gacha 的公開做法）。
//! token 一律以解碼後的原文在記憶體中傳遞，只在組 URL 時編碼一次；錯誤訊息一律遮蔽。

use crate::db::{Account, Store};
use crate::games::{pool_type_name, GAME_ENDFIELD};
use crate::http::{self, do_request, HttpError, RealSleep, Sleeper, USER_AGENT};
use crate::jobs::Reporter;
use crate::record::{parse_endfield_record, Record};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::Duration;

pub const ERR_TOKEN_EXPIRED: &str = "抽卡 token 已失效（40100）";

pub fn valid_provider(p: &str) -> bool {
    p == "gryphline" || p == "hypergryph"
}

fn oauth_app_code(p: &str) -> &'static str {
    if p == "gryphline" {
        "3dacefa138426cfe"
    } else {
        "be36d44aa36bfb5b"
    }
}

pub fn login_url(p: &str) -> String {
    format!("https://user.{p}.com/")
}

pub fn token_url(p: &str) -> &'static str {
    if p == "gryphline" {
        "https://web-api.gryphline.com/cookie_store/account_token"
    } else {
        "https://web-api.hypergryph.com/account/info/hg"
    }
}

/// 各服務的基底網址；測試可換成本機模擬伺服器。
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub gacha: String,
    pub as_: String,
    pub binding: String,
    pub u8: String,
}

impl Endpoints {
    pub fn official(p: &str) -> Endpoints {
        Endpoints {
            gacha: format!("https://ef-webview.{p}.com"),
            as_: format!("https://as.{p}.com"),
            binding: format!("https://binding-api-account-prod.{p}.com"),
            u8: format!("https://u8.{p}.com"),
        }
    }
}

/// 限定申領 weponbox_…、重構 rerun_wpn_…、常駐帶 constant。
pub fn weapon_pool_type(pool_id: &str, api_type: &str) -> String {
    let t = api_type.to_lowercase();
    if t == "special" || t == "constant" || t == "rerun" {
        return format!("weapon_{t}");
    }
    let v = pool_id.to_lowercase();
    if v.contains("constant") {
        "weapon_constant".into()
    } else if v.starts_with("rerun") || v.contains("rerun_") {
        "weapon_rerun".into()
    } else {
        "weapon_special".into()
    }
}

/// 接受純 token，或直接貼上 token 頁的整段 JSON。
pub fn normalize_account_token(s: &str) -> String {
    let s = s.trim();
    if s.starts_with('{') {
        if let Ok(v) = serde_json::from_str::<Value>(s) {
            let d = &v["data"];
            if let Some(c) = d["content"].as_str().filter(|x| !x.is_empty()) {
                return c.to_string();
            }
            return d["token"].as_str().unwrap_or("").to_string();
        }
    }
    s.trim_matches(|c| c == '"' || c == '\'' || c == ' ' || c == '\r' || c == '\n' || c == '\t').to_string()
}

/// 貼上 % 編碼字串則解一次（不把 + 當空白）。
pub fn decode_token(t: &str) -> String {
    let t = t.trim();
    if t.contains('%') {
        if let Ok(d) = percent_encoding::percent_decode_str(t).decode_utf8() {
            return d.into_owned();
        }
    }
    t.to_string()
}

/// 國服固定 "1"；國際服用角色的 serverId（亞服 2、歐美 3）。
pub fn effective_server_id(p: &str, role_server: &str) -> String {
    if p == "hypergryph" {
        "1".into()
    } else if role_server.is_empty() {
        "2".into()
    } else {
        role_server.into()
    }
}

fn flex(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

#[derive(Clone, Debug, Default)]
pub struct Role {
    pub server_id: String,
    pub server_name: String,
    pub name: String,
    pub role_id: String,
}

fn parse_role(v: &Value) -> Role {
    let nick = v["nickName"].as_str().filter(|s| !s.is_empty()).or_else(|| v["nickname"].as_str()).unwrap_or("");
    Role { server_id: flex(&v["serverId"]), server_name: v["serverName"].as_str().unwrap_or("").into(), name: nick.into(), role_id: flex(&v["roleId"]) }
}

#[derive(Clone, Debug, Default)]
pub struct Binding {
    pub uid: String,
    pub roles: Vec<Role>,
}

pub struct Hg<'a> {
    pub client: reqwest::blocking::Client,
    pub ep: Endpoints,
    pub sleeper: &'a dyn Sleeper,
}

fn host_of(u: &str) -> String {
    url::Url::parse(u).ok().and_then(|x| x.host_str().map(String::from)).unwrap_or_default()
}

impl Hg<'_> {
    fn hg(&self, method: &str, u: &str, body: Option<Value>, secrets: &[&str]) -> Result<Value, String> {
        let body_s = body.map(|b| b.to_string());
        let (status, raw) = do_request(
            &self.client,
            &|c| {
                let mut rb = if method == "POST" { c.post(u) } else { c.get(u) };
                rb = rb.header("User-Agent", USER_AGENT);
                if let Some(b) = &body_s {
                    rb = rb.header("Content-Type", "application/json;charset=UTF-8").body(b.clone());
                }
                rb
            },
            &|st, _| if st >= 500 { Err(HttpError::Retry(format!("HTTP {st}"))) } else { Ok(()) },
            secrets,
            self.sleeper,
        )
        .map_err(|e| e.message())?;
        let v: Value = serde_json::from_slice(&raw).map_err(|_| format!("HTTP {status}，回應無法解析"))?;
        let code = if v.get("status").map(|x| !x.is_null()).unwrap_or(false) { v["status"].as_i64() } else { v["code"].as_i64() };
        if code != Some(0) {
            let msg = v["msg"].as_str().filter(|s| !s.is_empty()).or_else(|| v["message"].as_str()).unwrap_or("");
            let c = code.map(|c| c.to_string()).unwrap_or_else(|| "?".into());
            return Err(http::redact(&format!("{} 回傳錯誤（HTTP {status} / {c}）：{msg}", host_of(u)), secrets));
        }
        Ok(v["data"].clone())
    }

    pub fn grant_oauth(&self, provider: &str, account_token: &str) -> Result<String, String> {
        let d = self
            .hg("POST", &format!("{}/user/oauth2/v2/grant", self.ep.as_), Some(json!({"type": 1, "appCode": oauth_app_code(provider), "token": account_token})), &[account_token])
            .map_err(|e| format!("帳號 token 換取授權失敗（token 可能已失效，請重新登入取得）：{e}"))?;
        d["token"].as_str().filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "授權回應缺少 token".into())
    }

    /// 某款遊戲（appCode：endfield、arknights）在這個帳號下綁定的項目（原始 JSON）。
    pub fn binding_raw(&self, oauth: &str, app_code: &str) -> Result<Vec<Value>, String> {
        let q: String = url::form_urlencoded::Serializer::new(String::new()).append_pair("token", oauth).append_pair("appCode", app_code).finish();
        let d = self
            .hg("GET", &format!("{}/account/binding/v1/binding_list?{q}", self.ep.binding), None, &[oauth])
            .map_err(|e| format!("取得綁定角色失敗：{e}"))?;
        let list = d["list"].as_array().cloned().unwrap_or_default();
        // 終末地沿用舊行為（找不到就取第一個）；其他遊戲一定要對得上
        let pick = list.iter().find(|a| a["appCode"] == app_code).or_else(|| if app_code == "endfield" { list.first() } else { None });
        Ok(pick.and_then(|a| a["bindingList"].as_array().cloned()).unwrap_or_default())
    }

    pub fn binding_list(&self, oauth: &str) -> Result<Vec<Binding>, String> {
        Ok(self
            .binding_raw(oauth, "endfield")?
            .iter()
            .map(|b| Binding { uid: flex(&b["uid"]), roles: b["roles"].as_array().map(|r| r.iter().map(parse_role).collect()).unwrap_or_default() })
            .collect())
    }

    pub fn u8_token_by_uid(&self, uid: &str, oauth: &str) -> Result<String, String> {
        let d = self
            .hg("POST", &format!("{}/account/binding/v1/u8_token_by_uid", self.ep.binding), Some(json!({"uid": uid, "token": oauth})), &[oauth])
            .map_err(|e| format!("換取抽卡 token 失敗：{e}"))?;
        d["token"].as_str().filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "u8 token 回應為空".into())
    }

    pub fn confirm_server(&self, u8: &str, server_id: &str) -> Result<(), String> {
        self.hg("POST", &format!("{}/game/role/v1/confirm_server", self.ep.u8), Some(json!({"token": u8, "serverId": server_id})), &[u8]).map(|_| ())
    }

    pub fn query_role_list(&self, u8: &str, server_id: &str) -> Result<(String, Vec<Role>), String> {
        let d = self.hg("POST", &format!("{}/game/role/v1/query_role_list", self.ep.u8), Some(json!({"token": u8, "serverId": server_id})), &[u8])?;
        Ok((flex(&d["uid"]), d["roles"].as_array().map(|r| r.iter().map(parse_role).collect()).unwrap_or_default()))
    }
}

pub struct GachaClient<'a> {
    pub hg: &'a Hg<'a>,
    pub server_id: String,
    pub token: String,
    confirmed: bool,
}

impl<'a> GachaClient<'a> {
    pub fn new(hg: &'a Hg<'a>, server_id: &str, token: &str) -> Self {
        GachaClient { hg, server_id: server_id.into(), token: token.into(), confirmed: false }
    }

    fn get(&mut self, path: &str, q: &[(&str, &str)]) -> Result<Value, String> {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in q {
            ser.append_pair(k, v);
        }
        ser.append_pair("lang", "zh-tw").append_pair("token", &self.token).append_pair("server_id", &self.server_id);
        let u = format!("{}{}?{}", self.hg.ep.gacha, path, ser.finish());
        loop {
            let tok = self.token.clone();
            let res = do_request(
                &self.hg.client,
                &|c| c.get(&u).header("User-Agent", USER_AGENT),
                &|st, body| {
                    let v: Value = serde_json::from_slice(body).map_err(|_| HttpError::Retry(format!("HTTP {st}，回應無法解析")))?;
                    match v["code"].as_i64() {
                        Some(0) => Ok(()),
                        Some(40100) => Err(HttpError::Permanent(ERR_TOKEN_EXPIRED.into())),
                        c => Err(HttpError::Retry(format!("API 錯誤 {}：{}", c.unwrap_or(-1), v["msg"].as_str().unwrap_or("")))),
                    }
                },
                &[&tok],
                self.hg.sleeper,
            );
            match res {
                Err(HttpError::Permanent(m)) if m == ERR_TOKEN_EXPIRED && !self.confirmed => {
                    // 第一次遇到 40100 時嘗試 confirm_server 一次
                    self.confirmed = true;
                    if self.hg.confirm_server(&self.token, &self.server_id).is_ok() {
                        continue;
                    }
                    return Err(ERR_TOKEN_EXPIRED.into());
                }
                Err(e) => return Err(e.message()),
                Ok((_, b)) => {
                    let v: Value = serde_json::from_slice(&b).map_err(|_| "回應無法解析".to_string())?;
                    return Ok(v["data"].clone());
                }
            }
        }
    }

    /// 依 seq_id 游標翻頁；遇到已存在的紀錄就停止（增量）。中途失敗仍回傳已取得的部分。
    pub fn fetch_all(&mut self, path: &str, extra: &[(&str, &str)], kind: &str, pool_type: &str, known: &HashSet<String>, rep: &dyn Reporter, label: &str, total_added: i64) -> (Vec<Record>, Result<(), String>) {
        let mut out = vec![];
        let mut cursor = String::new();
        let mut page = 1;
        loop {
            if rep.cancelled() {
                return (out, Err("已取消".into()));
            }
            rep.stage(&format!("同步 {label}：第 {page} 頁（已新增 {total_added} 筆）"));
            let mut q: Vec<(&str, &str)> = extra.to_vec();
            if !cursor.is_empty() {
                q.push(("seq_id", &cursor));
            }
            let d = match self.get(path, &q) {
                Ok(d) => d,
                Err(e) => return (out, Err(e)),
            };
            let list = d["list"].as_array().cloned().unwrap_or_default();
            if list.is_empty() {
                return (out, Ok(()));
            }
            let mut hit = false;
            for raw in &list {
                let r = parse_endfield_record(kind, pool_type, &raw.to_string());
                if r.seq_id.is_empty() {
                    continue;
                }
                if known.contains(&r.seq_id) {
                    hit = true;
                    continue;
                }
                out.push(r);
            }
            let last = parse_endfield_record(kind, pool_type, &list[list.len() - 1].to_string());
            if hit || !d["hasMore"].as_bool().unwrap_or(false) || last.seq_id.is_empty() || last.seq_id == cursor {
                return (out, Ok(()));
            }
            cursor = last.seq_id;
            page += 1;
            let ms = 500 + rand::random::<u64>() % 500;
            if !self.hg.sleeper.sleep(Duration::from_millis(ms)) {
                return (out, Err("已取消".into()));
            }
        }
    }

    pub fn char_pool_types(&mut self) -> Vec<String> {
        let fallback: Vec<String> = ["E_CharacterGachaPoolType_Special", "E_CharacterGachaPoolType_Rerun", "E_CharacterGachaPoolType_Joint", "E_CharacterGachaPoolType_Standard", "E_CharacterGachaPoolType_Beginner"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        match self.get("/api/record/char/meta", &[]) {
            Ok(d) => {
                let mut seen = HashSet::new();
                let v: Vec<String> = d["tabs"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|t| t["poolType"].as_str().map(String::from))
                    .filter(|t| !t.is_empty() && seen.insert(t.clone()))
                    .collect();
                if v.is_empty() {
                    fallback
                } else {
                    v
                }
            }
            Err(_) => fallback,
        }
    }

    pub fn weapon_pools(&mut self) -> Result<Vec<(String, String, String)>, String> {
        let d = self.get("/api/record/weapon/pool", &[])?;
        Ok(d.as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|p| (p["poolId"].as_str().unwrap_or("").to_string(), p["poolName"].as_str().unwrap_or("").to_string(), p["poolType"].as_str().unwrap_or("").to_string()))
            .collect())
    }
}


/// 以帳號 token 加入帳號：回傳加入的角色數。
pub fn login(store: &Store, provider: &str, raw_token: &str, ep: &Endpoints, cancel: &dyn Fn() -> bool) -> Result<usize, String> {
    if !valid_provider(provider) {
        return Err("未知的伺服器".into());
    }
    let tok = normalize_account_token(raw_token);
    if tok.is_empty() {
        return Err("請貼上帳號 token".into());
    }
    let sl = RealSleep(cancel);
    let hg = Hg { client: http::client(), ep: ep.clone(), sleeper: &sl };
    let oauth = hg.grant_oauth(provider, &tok)?;
    let bs = hg.binding_list(&oauth)?;
    let mut added = 0;
    for b in bs {
        for role in b.roles {
            if role.role_id.is_empty() {
                continue;
            }
            store.upsert_endfield_account(
                &Account { provider: provider.into(), uid: b.uid.clone(), role_id: role.role_id, nickname: role.name, server_id: role.server_id, server_name: role.server_name, ..Default::default() },
                &tok,
            )?;
            added += 1;
        }
    }
    if added == 0 {
        return Err("這個帳號沒有綁定終末地角色（B 服需先到鷹角使用者中心綁定角色）".into());
    }
    Ok(added)
}

/// 手動 u8 token：識別角色並建立帳號（token 不保存），回傳帳號 ID。
pub fn manual_account(store: &Store, provider: &str, server_id: &str, u8: &str, ep: &Endpoints) -> Result<i64, String> {
    if !valid_provider(provider) {
        return Err("未知的伺服器".into());
    }
    let sid = effective_server_id(provider, server_id);
    let u8 = decode_token(u8);
    let never = || false;
    let sl = RealSleep(&never);
    let hg = Hg { client: http::client(), ep: ep.clone(), sleeper: &sl };
    let (uid, roles) = hg.query_role_list(&u8, &sid).map_err(|e| format!("u8 token 無法識別角色（可能已過期）：{e}"))?;
    let mut role = Role::default();
    for r in roles {
        if r.server_id == sid || role.role_id.is_empty() {
            role = r;
        }
    }
    if role.role_id.is_empty() {
        return Err("找不到此伺服器的角色".into());
    }
    store.upsert_endfield_account(&Account { provider: provider.into(), uid, role_id: role.role_id, nickname: role.name, server_id: sid, server_name: role.server_name, ..Default::default() }, "")
}

fn resolve_u8(store: &Store, acc: &Account, manual: &str, hg: &Hg, rep: &dyn Reporter) -> Result<String, String> {
    if acc.has_token {
        rep.stage("以帳號 token 換取抽卡 token…");
        let tok = store.account_token(acc)?;
        let oauth = hg.grant_oauth(&acc.provider, &tok)?;
        let mut uid = acc.uid.clone();
        if uid.is_empty() {
            for b in hg.binding_list(&oauth)? {
                if b.roles.iter().any(|r| r.role_id == acc.role_id) {
                    uid = b.uid.clone();
                }
            }
            if uid.is_empty() {
                return Err("此帳號 token 下找不到這個角色".into());
            }
        }
        return hg.u8_token_by_uid(&uid, &oauth);
    }
    let m = manual.trim();
    if m.is_empty() {
        return Err("此帳號沒有保存帳號 token，請輸入 u8 token 或重新登入".into());
    }
    Ok(decode_token(m))
}

/// 同步一個終末地帳號，回傳新增筆數。中途失敗時已取得的資料仍先寫入。
pub fn sync(store: &Store, acc: &Account, manual: &str, ep: &Endpoints, rep: &dyn Reporter, sleeper: &dyn Sleeper) -> Result<i64, String> {
    let hg = Hg { client: http::client(), ep: ep.clone(), sleeper };
    let u8 = resolve_u8(store, acc, manual, &hg, rep)?;
    let mut c = GachaClient::new(&hg, &effective_server_id(&acc.provider, &acc.server_id), &u8);
    let mut total = 0i64;

    let save = |c: &mut GachaClient, kind: &str, pt: &str, extra: &[(&str, &str)], label: &str, total: &mut i64| -> Result<(), String> {
        let known = store.known_seqs(acc.id, pt)?;
        let (recs, ferr) = c.fetch_all(if kind == "char" { "/api/record/char" } else { "/api/record/weapon" }, extra, kind, pt, &known, rep, label, *total);
        let n = store.insert_endfield_records(acc.id, &recs, "api")?;
        *total += n;
        rep.added(*total);
        ferr
    };

    rep.stage("取得角色卡池列表…");
    for pt in c.char_pool_types() {
        let label = pool_type_name(GAME_ENDFIELD, &pt);
        match save(&mut c, "char", &pt, &[("pool_type", &pt)], &label, &mut total) {
            Err(e) if e == ERR_TOKEN_EXPIRED || e == "已取消" => return finish(total, Err(e)),
            Err(e) => rep.warn(&format!("{label} 同步失敗：{e}")),
            Ok(()) => {}
        }
    }
    rep.stage("取得武器卡池列表…");
    match c.weapon_pools() {
        Err(e) => {
            if e == ERR_TOKEN_EXPIRED {
                return finish(total, Err(e));
            }
            rep.warn(&format!("武器卡池列表取得失敗：{e}"))
        }
        Ok(pools) => {
            let mut rerun = vec![];
            for (id, name, typ) in pools {
                if id.is_empty() {
                    continue;
                }
                let pt = weapon_pool_type(&id, &typ);
                if pt == "weapon_rerun" {
                    rerun.push(id);
                    continue;
                }
                let label = if name.is_empty() { id.clone() } else { name };
                if let Err(e) = save(&mut c, "weapon", &pt, &[("pool_id", &id)], &label, &mut total) {
                    if e == ERR_TOKEN_EXPIRED || e == "已取消" {
                        return finish(total, Err(e));
                    }
                    rep.warn(&format!("{label} 同步失敗：{e}"));
                }
            }
            if !rerun.is_empty() {
                let ids = rerun.join(",");
                if let Err(e) = save(&mut c, "weapon", "weapon_rerun", &[("pool_ids", &ids)], "重構申領", &mut total) {
                    if e == ERR_TOKEN_EXPIRED || e == "已取消" {
                        return finish(total, Err(e));
                    }
                    rep.warn(&format!("重構申領同步失敗：{e}"));
                }
            }
        }
    }
    store.touch_sync(acc.id)?;
    Ok(total)
}

fn finish(total: i64, e: Result<i64, String>) -> Result<i64, String> {
    match e {
        Err(m) if total > 0 => Err(format!("{m}（已先寫入 {total} 筆）")),
        other => other,
    }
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

    #[test]
    fn token_helpers() {
        assert_eq!(normalize_account_token(r#"{"code":0,"data":{"content":"abc"}}"#), "abc");
        assert_eq!(normalize_account_token(" 'abc' "), "abc");
        assert_eq!(decode_token("a%2Bb%2F%3D"), "a+b/=");
        assert_eq!(decode_token("a+b"), "a+b");
        assert_eq!(effective_server_id("hypergryph", "3"), "1");
        assert_eq!(effective_server_id("gryphline", ""), "2");
        assert_eq!(weapon_pool_type("rerun_wpn_x", ""), "weapon_rerun");
        assert_eq!(weapon_pool_type("x_constant", ""), "weapon_constant");
        assert_eq!(weapon_pool_type("weponbox_1", ""), "weapon_special");
    }

    #[test]
    fn full_sync_against_mock() {
        // 模擬伺服器：OAuth、綁定、u8、卡池 meta、兩頁角色紀錄、武器池與紀錄。
        let srv = testserver::start(|r| {
            let p = r.path.as_str();
            let ok = |d: serde_json::Value| (200, vec![], json!({"status": 0, "code": 0, "data": d}).to_string());
            if p.starts_with("/user/oauth2/v2/grant") {
                assert!(r.body.contains("ACCTOKEN"));
                return ok(json!({"token": "OAUTH"}));
            }
            if p.starts_with("/account/binding/v1/binding_list") {
                return ok(json!({"list": [{"appCode": "endfield", "bindingList": [{"uid": 777, "roles": [{"roleId": "R1", "serverId": "2", "nickName": "測試員", "serverName": "亞服"}]}]}]}));
            }
            if p.starts_with("/account/binding/v1/u8_token_by_uid") {
                return ok(json!({"token": "U8+/="}));
            }
            assert!(p.contains("token=U8%2B%2F%3D"), "u8 token 只編碼一次：{p}");
            if p.starts_with("/api/record/char/meta") {
                return ok(json!({"tabs": [{"poolType": "E_CharacterGachaPoolType_Special"}]}));
            }
            if p.starts_with("/api/record/char") {
                if p.contains("seq_id=2") {
                    return ok(json!({"list": [{"seqId": "1", "charId": "c", "charName": "乙", "rarity": 5, "poolId": "special_1_0_1"}], "hasMore": false}));
                }
                return ok(json!({"list": [
                    {"seqId": "3", "charId": "chr_0016_laevat", "charName": "甲", "rarity": 6, "poolId": "special_1_0_1", "gachaTs": "1700000000000"},
                    {"seqId": "2", "charId": "c", "charName": "乙", "rarity": 4, "poolId": "special_1_0_1"}], "hasMore": true}));
            }
            if p.starts_with("/api/record/weapon/pool") {
                return ok(json!([{"poolId": "weponbox_1_0_1", "poolName": "武器池", "poolType": "special"}]));
            }
            if p.starts_with("/api/record/weapon") {
                return ok(json!({"list": [{"seqId": "9", "weaponId": "w", "weaponName": "槍", "rarity": 6, "poolId": "weponbox_1_0_1"}], "hasMore": false}));
            }
            (404, vec![], "{}".into())
        });
        let ep = Endpoints { gacha: srv.base.clone(), as_: srv.base.clone(), binding: srv.base.clone(), u8: srv.base.clone() };
        let (_d, s) = temp_store();
        let never = || false;
        assert_eq!(login(&s, "gryphline", r#"{"data":{"content":"ACCTOKEN"}}"#, &ep, &never).unwrap(), 1);
        let acc = s.accounts().unwrap().remove(0);
        assert!(acc.has_token);
        assert_eq!(acc.nickname, "測試員");
        let rep = NullReporter::default();
        let n = sync(&s, &acc, "", &ep, &rep, &NoSleep).unwrap();
        assert_eq!(n, 4);
        // 再同步一次：遇到已存在的紀錄就停，不重複
        let n = sync(&s, &acc, "", &ep, &rep, &NoSleep).unwrap();
        assert_eq!(n, 0);
        let recs = s.pulls(acc.id, "").unwrap();
        assert_eq!(recs.len(), 4);
        assert_eq!(recs.iter().filter(|r| r.category == "weapon").count(), 1);
        // 錯誤與紀錄都不含 token
        for line in rep.log.lock().unwrap().iter() {
            assert!(!line.contains("ACCTOKEN") && !line.contains("U8+/="));
        }
    }

    #[test]
    fn expired_token_is_masked() {
        let srv = testserver::start(|r| {
            if r.path.starts_with("/game/role/v1/confirm_server") {
                return (200, vec![], json!({"code": 1, "msg": "no"}).to_string());
            }
            (200, vec![], json!({"code": 40100, "msg": "expired"}).to_string())
        });
        let ep = Endpoints { gacha: srv.base.clone(), as_: srv.base.clone(), binding: srv.base.clone(), u8: srv.base.clone() };
        let (_d, s) = temp_store();
        let id = s.upsert_endfield_account(&Account { provider: "gryphline".into(), uid: "1".into(), role_id: "r".into(), ..Default::default() }, "").unwrap();
        let acc = s.account(id).unwrap();
        let rep = NullReporter::default();
        let e = sync(&s, &acc, "SECRETU8", &ep, &rep, &NoSleep).unwrap_err();
        assert_eq!(e, ERR_TOKEN_EXPIRED);
        assert!(!e.contains("SECRETU8"));
    }
}
