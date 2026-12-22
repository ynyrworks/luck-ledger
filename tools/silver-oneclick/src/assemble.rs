//! 把本機取得的 role_id、region 與各池授權組成與 Go 直讀相容的完整字串：
//!   `role_id|region|poolID:grant|poolID:grant|...`
//!
//! 這裡的驗證刻意與 Go 端 `silver_direct.go::parseSilverAccess` 完全一致，
//! 確保產出的字串一定能被現有直讀接受（同一組 region / pool 代碼、同一組字元集）。

use crate::error::StageError;

/// region 數字碼 → 官方網域代號（與 Go silverRegions 一致）。
pub const REGIONS: &[(&str, &str)] = &[
    ("976", "asia"),
    ("977", "hmt"),
    ("978", "eu"),
    ("979", "na"),
];

/// 支援的卡池代碼（與 Go silverPoolIDs 一致）。
pub const POOLS: &[&str] = &["2001", "1001", "3001", "1002", "4001"];

const MAX_GRANT_LEN: usize = 8192;

#[derive(Clone)]
pub struct PoolGrant {
    pub pool_id: String,
    pub grant: String,
}

pub fn is_known_region(code: &str) -> bool {
    REGIONS.iter().any(|(c, _)| *c == code)
}

pub fn is_known_pool(id: &str) -> bool {
    POOLS.contains(&id)
}

/// 角色 ID：1~20 位數字（對應 Go silverRole `^[0-9]{1,20}$`）。
pub fn is_valid_role(role: &str) -> bool {
    !role.is_empty()
        && role.len() <= 20
        && role.bytes().all(|b| b.is_ascii_digit())
}

/// 授權字元集（對應 Go silverGrant `^[a-zA-Z0-9._~+/=%-]+$`）。
pub fn is_valid_grant(grant: &str) -> bool {
    !grant.is_empty()
        && grant.len() <= MAX_GRANT_LEN
        && grant.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'.' | b'_' | b'~' | b'+' | b'/' | b'=' | b'%' | b'-')
        })
}

/// 組出完整字串。不符合 Go 直讀接受條件時回傳遮蔽後的錯誤。
pub fn assemble(role: &str, region: &str, grants: &[PoolGrant]) -> Result<String, StageError> {
    if !is_valid_role(role) {
        return Err(StageError::assemble("取得的角色 ID 格式不符（應為 1~20 位數字）"));
    }
    if !is_known_region(region) {
        return Err(StageError::assemble(format!(
            "取得的區域碼 {} 不在支援清單（976/977/978/979）",
            region
        )));
    }
    if grants.is_empty() {
        return Err(StageError::assemble("未取得任何卡池授權"));
    }
    if grants.len() > POOLS.len() {
        return Err(StageError::assemble("卡池數量超出上限"));
    }
    let mut seen: Vec<&str> = Vec::new();
    let mut out = String::with_capacity(64);
    out.push_str(role);
    out.push('|');
    out.push_str(region);
    for g in grants {
        if !is_known_pool(&g.pool_id) {
            return Err(StageError::assemble(format!("取得了未知卡池代碼 {}", g.pool_id)));
        }
        if seen.contains(&g.pool_id.as_str()) {
            return Err(StageError::assemble(format!("卡池 {} 重複", g.pool_id)));
        }
        if !is_valid_grant(&g.grant) {
            // 不透露授權內容，只說明哪一池與原因。
            return Err(StageError::assemble(format!(
                "卡池 {} 的授權含不允許的字元或長度異常",
                g.pool_id
            )));
        }
        seen.push(&g.pool_id);
        out.push('|');
        out.push_str(&g.pool_id);
        out.push(':');
        out.push_str(&g.grant);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(id: &str, grant: &str) -> PoolGrant {
        PoolGrant { pool_id: id.into(), grant: grant.into() }
    }

    #[test]
    fn happy_path_single_pool() {
        let s = assemble("123456789", "976", &[g("2001", "abcDEF._~+/=%-123")]).unwrap();
        assert_eq!(s, "123456789|976|2001:abcDEF._~+/=%-123");
    }

    #[test]
    fn happy_path_all_pools() {
        let grants: Vec<_> = POOLS.iter().map(|p| g(p, "AA11")).collect();
        let s = assemble("1", "979", &grants).unwrap();
        assert!(s.starts_with("1|979|"));
        // 2 個固定欄位 + 5 池 = 以 | 分隔共 7 段。
        assert_eq!(s.split('|').count(), 2 + POOLS.len());
    }

    #[test]
    fn rejects_bad_role() {
        assert!(assemble("12a45", "976", &[g("2001", "AA")]).is_err());
        assert!(assemble("", "976", &[g("2001", "AA")]).is_err());
        assert!(assemble(&"9".repeat(21), "976", &[g("2001", "AA")]).is_err());
    }

    #[test]
    fn rejects_bad_region() {
        assert!(assemble("1", "999", &[g("2001", "AA")]).is_err());
    }

    #[test]
    fn rejects_unknown_pool() {
        assert!(assemble("1", "976", &[g("9999", "AA")]).is_err());
    }

    #[test]
    fn rejects_duplicate_pool() {
        assert!(assemble("1", "976", &[g("2001", "AA"), g("2001", "BB")]).is_err());
    }

    #[test]
    fn rejects_bad_grant_charset() {
        // 空白與中文都不在允許字元集內。
        assert!(assemble("1", "976", &[g("2001", "has space")]).is_err());
        assert!(assemble("1", "976", &[g("2001", "含中文")]).is_err());
        assert!(assemble("1", "976", &[g("2001", "")]).is_err());
    }

    #[test]
    fn rejects_overlong_grant() {
        let long = "A".repeat(MAX_GRANT_LEN + 1);
        assert!(assemble("1", "976", &[g("2001", &long)]).is_err());
    }

    #[test]
    fn error_never_leaks_grant() {
        let err = assemble("1", "976", &[g("2001", "bad char!")]).unwrap_err();
        assert!(!err.msg.contains("bad char"), "錯誤訊息不得含授權內容：{}", err.msg);
    }
}
