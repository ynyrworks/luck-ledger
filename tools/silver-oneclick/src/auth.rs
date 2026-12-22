//! 官方認證編排：串起「本機讀取 → 登入握手取 ticket → 逐卡池換 grant → 組字串」。
//! 以 trait 抽象，正式 OfficialAuth 打官方端點；測試用 FakeAuth 離線驅動整條流程。
//!
//! 流程對應 beta1.ps1 的 Invoke-SpTracker（乾淨重實作），全程只打官方端點、
//! 敏感值只在記憶體、用後清零、不寫檔不寫 log、畫面與診斷全遮蔽。

use crate::assemble;
use crate::error::{Stage, StageError};
use crate::gacha::{self, PoolReq};
use crate::he_local::{self, LocalLogin};
use crate::he_sdk::{self, SdkFail};
use crate::local::LocalSources;
use crate::mask;
use std::cell::RefCell;

/// 官方登入握手產出的工作階段（只存在於記憶體）。
pub struct Session {
    /// 角色 ID（1~20 位數字）。
    pub role_id: String,
    /// region 數字碼（976/977/978/979）＝ Beta 字串第二欄 worldId。
    pub region: String,
}

/// 遮蔽後的診斷收集器（輸出到 stderr，絕不含敏感值）。
#[derive(Default, Debug)]
pub struct Diag {
    lines: Vec<String>,
}

impl Diag {
    pub fn push(&mut self, line: impl Into<String>) {
        self.lines.push(line.into());
    }
    pub fn render(&self) -> String {
        self.lines.join("\n")
    }
}

/// 認證器抽象。正式實作打官方端點；測試用假實作離線驅動整條流程。
pub trait Authenticator {
    fn login(&self, src: &LocalSources, diag: &mut Diag) -> Result<Session, StageError>;
    fn pool_grant(&self, session: &Session, pool_id: &str, diag: &mut Diag) -> Result<String, StageError>;
    fn pools(&self) -> Vec<String> {
        assemble::POOLS.iter().map(|s| s.to_string()).collect()
    }
}

/// world 數字碼 → (region 名稱, 時區位移秒)。與 Go silverRegions 的 region 名一致。
fn world_info(world_id: &str) -> Option<(&'static str, &'static str)> {
    match world_id {
        "976" => Some(("asia", "28800")),
        "977" => Some(("hmt", "28800")),
        "978" => Some(("eu", "3600")),
        "979" => Some(("na", "-18000")),
        _ => None,
    }
}

/// 從角色清單挑一個：優先比對 KV 的 worldId，否則取最近更新（清單已由新到舊排序）。
fn pick_role<'a>(roles: &'a [he_sdk::Role], kv_world_id: &str) -> Option<&'a he_sdk::Role> {
    if !kv_world_id.is_empty() {
        if let Some(r) = roles.iter().find(|r| r.server_id == kv_world_id) {
            return Some(r);
        }
    }
    roles.first()
}

/// 登入後保留在記憶體的上下文（敏感欄位於 Drop 清零）。
struct LoginCtx {
    login: LocalLogin, // channel/hei token 於 Drop 清零
    udid: String,
    region: &'static str,
    time_offset: &'static str,
    world_id: String,
    role_id: String,
    user_id: String,
    gacha_host: String,
}

impl Drop for LoginCtx {
    fn drop(&mut self) {
        mask::zeroize_string(&mut self.udid);
    }
}

/// 正式認證器（打官方端點）。login 後把上下文存於內部，供逐池 pool_grant 使用。
#[derive(Default)]
pub struct OfficialAuth {
    ctx: RefCell<Option<LoginCtx>>,
}

/// 只做本機部分（讀取並解密 onekey、讀 udid、依 KV 推測伺服器），不連任何網路、不輸出任何值。
/// 供 --check 在主人本機驗證「本機這半」是否就緒。
pub fn probe_local(src: &LocalSources, diag: &mut Diag) -> Result<(), StageError> {
    let data_dir = he_local::data_dir_of(&src.sdk_kv);
    let login = he_local::read_local_login(&data_dir)?;
    diag.push("本機登入工作階段：已讀取並以 DPAPI + AES 解密成功（ChannelToken/HeiToken 齊備）。");

    match win::device_udid() {
        Some(_) => diag.push("DeviceUDID：已自登錄讀到。"),
        None => diag.push("DeviceUDID：未讀到（請確認用官方啟動器啟動過遊戲）。"),
    }

    let world_id = if !login.kv_world_id.is_empty() {
        login.kv_world_id.clone()
    } else {
        login.user_server_id.clone()
    };
    if world_id.is_empty() {
        diag.push("伺服器碼：本機未直接保存，將於線上角色查詢時確認。");
    } else if let Some((region, _)) = world_info(&world_id) {
        diag.push(format!("伺服器：{}（{}）。", world_id, region));
    } else {
        diag.push(format!("伺服器：{}（尚未支援，可能無法讀取）。", world_id));
    }
    Ok(())
}

fn map_sdk_fail(stage: Stage, f: SdkFail) -> StageError {
    // 不回傳官方原始訊息，只帶代碼，避免洩漏。
    let auth_expired = matches!(f.code, 1028 | 401 | 1001);
    let msg = if auth_expired {
        format!("遊戲登入已失效或過期（代碼 {}）。請啟動遊戲重新登入後再試。", f.code)
    } else if f.code == -1 {
        f.message
    } else {
        format!("官方登入端點回傳非成功代碼（{}）。", f.code)
    };
    StageError::new(stage, 4, msg)
}

impl Authenticator for OfficialAuth {
    fn login(&self, src: &LocalSources, diag: &mut Diag) -> Result<Session, StageError> {
        let data_dir = he_local::data_dir_of(&src.sdk_kv);
        let login = he_local::read_local_login(&data_dir)?;
        diag.push("本機登入工作階段：已讀取並解密（欄位齊備）。");

        let udid = win::device_udid()
            .ok_or_else(|| StageError::local("找不到啟動器 DeviceUDID（登錄）。請確認已用官方啟動器啟動過遊戲。"))?;

        let mut role_id = login.kv_role_id.clone();
        let mut world_id = login.kv_world_id.clone();
        let mut user_id = if !login.kv_user_id.is_empty() {
            login.kv_user_id.clone()
        } else {
            login.sdk_uid.clone()
        };

        match he_sdk::role_query(&login, &udid) {
            Ok(roles) if !roles.is_empty() => {
                if let Some(r) = pick_role(&roles, &login.kv_world_id) {
                    role_id = r.role_id.clone();
                    world_id = r.server_id.clone();
                    if !r.user_id.is_empty() {
                        user_id = r.user_id.clone();
                    }
                }
                diag.push(format!("角色查詢：取得 {} 個角色，已選定。", roles.len()));
            }
            Ok(_) => {
                if world_id.is_empty() && !login.user_server_id.is_empty() {
                    world_id = login.user_server_id.clone();
                }
                diag.push("角色查詢：官方未回傳角色，改用本機 KV 的角色資訊。");
            }
            Err(f) => {
                if world_id.is_empty() && !login.user_server_id.is_empty() {
                    world_id = login.user_server_id.clone();
                }
                // 角色查詢失敗非致命，但若是登入過期則直接明示。
                if matches!(f.code, 1028 | 401 | 1001) {
                    return Err(map_sdk_fail(Stage::Login, f));
                }
                diag.push("角色查詢失敗（非致命），改用本機 KV 的角色資訊。");
            }
        }

        if role_id.is_empty() || world_id.is_empty() || user_id.is_empty() {
            return Err(StageError::new(Stage::Login, 4, "本機登入資訊不完整（缺角色／伺服器／使用者 ID）。請在遊戲內登入一次。"));
        }
        let (region, time_offset) = world_info(&world_id)
            .ok_or_else(|| StageError::new(Stage::Login, 4, format!("伺服器 {} 尚未支援。", world_id)))?;
        let gacha_host = format!("pd-release-{}-gacha.silverpalacegame.com", region);

        diag.push(format!("帳號：角色 {}、伺服器 {}（{}）。", mask::ident(&role_id), world_id, region));

        let session = Session { role_id: role_id.clone(), region: world_id.clone() };
        *self.ctx.borrow_mut() = Some(LoginCtx {
            login,
            udid,
            region,
            time_offset,
            world_id,
            role_id,
            user_id,
            gacha_host,
        });
        Ok(session)
    }

    fn pool_grant(&self, _session: &Session, pool_id: &str, _diag: &mut Diag) -> Result<String, StageError> {
        let ctx_ref = self.ctx.borrow();
        let ctx = ctx_ref
            .as_ref()
            .ok_or_else(|| StageError::new(Stage::PoolGrant, 4, "內部錯誤：尚未完成登入"))?;

        // 每個卡池換取一張新的 ticket（與公開腳本一致）。
        let mut ticket = he_sdk::authorize(&ctx.login, &ctx.udid).map_err(|f| map_sdk_fail(Stage::PoolGrant, f))?;

        let req = PoolReq {
            gacha_host: &ctx.gacha_host,
            region: ctx.region,
            time_offset: ctx.time_offset,
            pool_id,
            role_id: &ctx.role_id,
            world_id: &ctx.world_id,
            user_id: &ctx.user_id,
            udid: &ctx.udid,
            ticket: &ticket,
            timestamp: gacha::now_unix(),
        };
        let result = gacha::get_pool_token(&req);
        mask::zeroize_string(&mut ticket);
        result
    }
}

// win 在非測試建置下由 OfficialAuth 使用。
use crate::win;

#[cfg(test)]
pub mod testsupport {
    //! 供 pipeline 測試用的假認證器，回傳明顯合成、去識別化的值，不連任何網路。
    use super::*;

    pub struct FakeAuth {
        pub role_id: String,
        pub region: String,
    }

    impl Default for FakeAuth {
        fn default() -> Self {
            FakeAuth { role_id: "123456789".into(), region: "976".into() }
        }
    }

    impl Authenticator for FakeAuth {
        fn login(&self, _src: &LocalSources, diag: &mut Diag) -> Result<Session, StageError> {
            diag.push("（測試）假登入成功");
            Ok(Session { role_id: self.role_id.clone(), region: self.region.clone() })
        }
        fn pool_grant(&self, _session: &Session, pool_id: &str, _diag: &mut Diag) -> Result<String, StageError> {
            Ok(format!("FAKEGRANT-{}", pool_id))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(server: &str, updated: i64) -> he_sdk::Role {
        he_sdk::Role {
            role_id: format!("r{server}"),
            server_id: server.into(),
            user_id: format!("u{server}"),
            updated_at: updated,
        }
    }

    #[test]
    fn world_info_maps_known() {
        assert_eq!(world_info("976"), Some(("asia", "28800")));
        assert_eq!(world_info("979"), Some(("na", "-18000")));
        assert_eq!(world_info("999"), None);
    }

    #[test]
    fn pick_role_prefers_kv_world() {
        let roles = vec![role("979", 100), role("976", 50)];
        // 清單已由新到舊；但 KV worldId=976 時應優先選 976。
        assert_eq!(pick_role(&roles, "976").unwrap().server_id, "976");
    }

    #[test]
    fn pick_role_falls_back_to_most_recent() {
        let roles = vec![role("979", 100), role("976", 50)];
        assert_eq!(pick_role(&roles, "").unwrap().server_id, "979");
        // KV worldId 不在清單內也退回最近更新。
        assert_eq!(pick_role(&roles, "978").unwrap().server_id, "979");
    }

    #[test]
    fn map_sdk_fail_marks_expired() {
        let e = map_sdk_fail(Stage::PoolGrant, SdkFail { code: 1028, message: "x".into() });
        assert!(e.msg.contains("重新登入"));
        assert_eq!(e.code, 4);
    }
}
