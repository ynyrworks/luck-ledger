//! 官方登入握手：對 login.elementagames.com 以 P-256 ECDH + AES-256-GCM 封裝請求，
//! 實作 passport/authorize（取 ticket）與 passport/role/query（取角色）。
//! 對應 beta1.ps1 的 Invoke-HeSdkCall / Invoke-HeAuthorize / Invoke-HeRoleQuery（乾淨重實作）。

use crate::he_crypto;
use crate::he_local::LocalLogin;
use crate::mask;
use crate::win;
use rand_core::{OsRng, RngCore};

const SDK_HOST: &str = "login.elementagames.com";
const SDK_BASE_OBJECT: &str = "/v3/"; // 物件名前綴（對應 SdkBaseUrl）
const SERVER_PUB: &str =
    "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEkd8yy112w3su3dipez5r14KmsZ1U7Yz4lWB6KOwQgbSg5i2/c6c1qwPaVvNngZq5TNw6itYAlIn7U5MrLcT5GQ==";

/// 官方呼叫失敗：帶官方代碼（供上層判斷登入是否過期），訊息已遮蔽。
pub struct SdkFail {
    pub code: i64,
    pub message: String,
}

pub struct Role {
    pub role_id: String,
    pub server_id: String,
    pub user_id: String,
    pub updated_at: i64,
}

fn guid_n(upper: bool) -> String {
    let mut b = [0u8; 16];
    OsRng.fill_bytes(&mut b);
    let h = he_crypto::to_hex(&b);
    if upper { h.to_uppercase() } else { h }
}

/// 單次 SDK 呼叫：新建 ECDH 工作階段、封裝 body、POST、解密回應 data。
fn he_sdk_call(
    path: &str,
    body_obj: &serde_json::Value,
    login: &LocalLogin,
    udid: &str,
) -> Result<serde_json::Value, SdkFail> {
    let fail = |code: i64, m: &str| SdkFail { code, message: m.to_string() };

    let ecdh = he_crypto::create_ecdh_session(SERVER_PUB)
        .map_err(|_| fail(-1, "建立加密工作階段失敗"))?;
    let mut body_json = serde_json::to_string(body_obj).map_err(|_| fail(-1, "請求序列化失敗"))?;
    let nonce = he_crypto::random_nonce();
    let sealed = he_crypto::aes_gcm_seal(&ecdh.shared_key, &nonce, body_json.as_bytes())
        .map_err(|_| fail(-1, "請求加密失敗"))?;
    mask::zeroize_string(&mut body_json);
    let cipher_b64 = he_crypto::b64_encode(&sealed);

    let headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Lys-Service".to_string(), "app".to_string()),
        ("Lys-Client-Pub".to_string(), ecdh.client_spki_b64.clone()),
        ("lys-request-base64encoded".to_string(), "true".to_string()),
        ("sdk-udid".to_string(), udid.to_string()),
        ("sdk-appid".to_string(), "silver".to_string()),
        ("sdk-channelname".to_string(), login.channel_name.clone()),
        ("sdk-gameversion".to_string(), login.game_ver.clone()),
        ("sdk-platform".to_string(), "windows".to_string()),
        ("Lys-TraceId".to_string(), guid_n(false)),
        ("Lys-DcAppId".to_string(), "silver_pcen_prod".to_string()),
        ("Lys-SessionId".to_string(), guid_n(true)),
        ("Lys-PageSource".to_string(), "login".to_string()),
    ];

    let object = format!("{}{}", SDK_BASE_OBJECT, path);
    let resp = win::https_request("POST", SDK_HOST, &object, &headers, cipher_b64.as_bytes(), 20_000)
        .map_err(|_| fail(-1, "連線官方登入端點失敗或逾時"))?;

    let envelope: serde_json::Value =
        serde_json::from_slice(&resp.body).map_err(|_| fail(-1, "官方回應非有效 JSON"))?;
    let code = envelope.get("code").and_then(|c| c.as_i64()).unwrap_or(-1);
    if code != 0 {
        return Err(fail(code, "官方登入端點回傳非成功代碼"));
    }
    let data_b64 = envelope
        .get("data")
        .and_then(|d| d.as_str())
        .ok_or_else(|| fail(-1, "官方回應缺少 data"))?;
    let enc = he_crypto::b64_decode(data_b64).map_err(|_| fail(-1, "官方回應 data base64 異常"))?;
    let mut dec = he_crypto::aes_gcm_open(&ecdh.shared_key, &enc).map_err(|_| fail(-1, "官方回應解密失敗"))?;
    let data: serde_json::Value =
        serde_json::from_slice(&dec).map_err(|_| fail(-1, "官方回應 data 非有效 JSON"))?;
    mask::zeroize(&mut dec);
    Ok(data)
}

fn jstr(v: &serde_json::Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

/// 取得一次性 ticket。
pub fn authorize(login: &LocalLogin, udid: &str) -> Result<String, SdkFail> {
    let body = serde_json::json!({
        "channelToken": login.channel_token,
        "heiToken": login.hei_token,
        "udid": udid,
        "channelName": login.channel_name,
    });
    let data = he_sdk_call("api/v3/passport/authorize", &body, login, udid)?;
    let ticket = jstr(&data, "ticket");
    if ticket.is_empty() {
        return Err(SdkFail { code: -2, message: "官方未回傳 ticket".to_string() });
    }
    Ok(ticket)
}

/// 查詢角色（silver，依更新時間新到舊）。
pub fn role_query(login: &LocalLogin, udid: &str) -> Result<Vec<Role>, SdkFail> {
    let body = serde_json::json!({
        "channelToken": login.channel_token,
        "heiToken": login.hei_token,
        "roleQueryScope": "AUTO_ASSOCIATED",
    });
    let data = he_sdk_call("api/v3/passport/role/query", &body, login, udid)?;
    let list = data.get("list").and_then(|l| l.as_array()).cloned().unwrap_or_default();
    let mut roles: Vec<Role> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for r in &list {
        if jstr(r, "appId") != "silver" {
            continue;
        }
        let role_id = jstr(r, "roleUid");
        if role_id.is_empty() {
            continue;
        }
        let server_id = jstr(r, "serverId");
        let key = format!("{}:{}", server_id, role_id);
        if !seen.insert(key) {
            continue;
        }
        roles.push(Role {
            role_id,
            server_id,
            user_id: jstr(r, "sdkUid"),
            updated_at: r.get("updatedAt").and_then(|u| u.as_i64()).unwrap_or(0),
        });
    }
    roles.sort_by_key(|r| std::cmp::Reverse(r.updated_at));
    Ok(roles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_n_shapes() {
        let lower = guid_n(false);
        let upper = guid_n(true);
        assert_eq!(lower.len(), 32);
        assert!(lower.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert!(upper.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase() || c.is_ascii_digit()));
    }
}
