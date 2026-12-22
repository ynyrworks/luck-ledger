//! 逐卡池換取讀取授權（grant）：固定鍵序組 query，md5_hex(query + GachaSecret) 當 sign，
//! GET pd-release-<region>-gacha.silverpalacegame.com/gacha/redirect，從回應 HTML 擷取
//! GACHA_ACCESS_TOKEN。對應 beta1.ps1 的 Get-PoolToken（乾淨重實作）。

use crate::error::StageError;
use crate::he_crypto::{escape_data, md5_hex};
use crate::win;
use std::time::{SystemTime, UNIX_EPOCH};

const GACHA_SECRET: &str = "x8flJNZFMnUbEoJtueR2cyr0ytNEfs7h";

#[allow(clippy::too_many_arguments)]
pub struct PoolReq<'a> {
    pub gacha_host: &'a str,
    pub region: &'a str,
    pub time_offset: &'a str,
    pub pool_id: &'a str,
    pub role_id: &'a str,
    pub world_id: &'a str,
    pub user_id: &'a str,
    pub udid: &'a str,
    pub ticket: &'a str,
    pub timestamp: i64,
}

/// 依固定鍵序組出待簽字串 `k=escape(v)&...`（順序必須與官方一致）。
fn build_query(req: &PoolReq) -> String {
    let ts = req.timestamp.to_string();
    let pairs: [(&str, &str); 12] = [
        ("inapp", "1"),
        ("lang", "c_en"),
        ("packtype", "release"),
        ("pool_id", req.pool_id),
        ("region", req.region),
        ("role_id", req.role_id),
        ("ticket", req.ticket),
        ("timeoffset", req.time_offset),
        ("timestamp", &ts),
        ("udid", req.udid),
        ("user_id", req.user_id),
        ("world_id", req.world_id),
    ];
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", k, escape_data(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn sign(query: &str) -> String {
    md5_hex(format!("{}{}", query, GACHA_SECRET).as_bytes())
}

/// 從回應 HTML 擷取 `GACHA_ACCESS_TOKEN = "..."`。
fn extract_token(html: &str) -> Option<String> {
    let marker = "GACHA_ACCESS_TOKEN";
    let start = html.find(marker)? + marker.len();
    let rest = &html[start..];
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=')?;
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    let tok = &rest[..end];
    if tok.is_empty() {
        None
    } else {
        Some(tok.to_string())
    }
}

/// 現在的 Unix 秒。
pub fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// 換取單一卡池的 grant。失敗（含空 token）回傳遮蔽後的錯誤。
pub fn get_pool_token(req: &PoolReq) -> Result<String, StageError> {
    let query = build_query(req);
    let sign = sign(&query);
    let object = format!("/gacha/redirect?{}&sign={}", query, sign);
    let resp = win::https_request("GET", req.gacha_host, &object, &[], &[], 20_000)
        .map_err(|_| StageError::pool_failed("連線官方授權端點失敗或逾時"))?;
    let html = String::from_utf8_lossy(&resp.body);
    extract_token(&html).ok_or_else(|| StageError::pool_failed("官方未回傳授權（可能登入已過期或此池無資料）"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req() -> PoolReq<'static> {
        PoolReq {
            gacha_host: "pd-release-asia-gacha.silverpalacegame.com",
            region: "asia",
            time_offset: "28800",
            pool_id: "2001",
            role_id: "123",
            world_id: "976",
            user_id: "u1",
            udid: "dev-udid",
            ticket: "tk+/=",
            timestamp: 1_700_000_000,
        }
    }

    #[test]
    fn query_key_order_and_escape() {
        let q = build_query(&req());
        assert_eq!(
            q,
            "inapp=1&lang=c_en&packtype=release&pool_id=2001&region=asia&role_id=123&ticket=tk%2B%2F%3D&timeoffset=28800&timestamp=1700000000&udid=dev-udid&user_id=u1&world_id=976"
        );
    }

    #[test]
    fn sign_is_md5_of_query_plus_secret() {
        let q = build_query(&req());
        let expected = crate::he_crypto::md5_hex(format!("{}{}", q, GACHA_SECRET).as_bytes());
        assert_eq!(sign(&q), expected);
        assert_eq!(expected.len(), 32);
    }

    #[test]
    fn extract_token_variants() {
        assert_eq!(
            extract_token(r#"var x; GACHA_ACCESS_TOKEN = "abc123/=+" ; more"#).as_deref(),
            Some("abc123/=+")
        );
        assert_eq!(extract_token(r#"GACHA_ACCESS_TOKEN="t2""#).as_deref(), Some("t2"));
        assert_eq!(extract_token("no token here"), None);
        assert_eq!(extract_token(r#"GACHA_ACCESS_TOKEN = """#), None);
    }
}
