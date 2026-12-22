//! 流程編排與命令列進入點。
//!
//! 輸出約定（Go 端依此判讀）：
//!   - 成功：stdout 只有「一行」完整字串（結尾換行），接著立即清零記憶體；離開碼 0。
//!   - 失敗：stdout 空；stderr 為遮蔽後的分段診斷；離開碼見 error.rs。
//!   - 不論成敗，絕不寫檔、不寫 log、不把任何敏感值送第三方。

use crate::assemble::{self, PoolGrant};
use crate::auth::{Authenticator, Diag, OfficialAuth};
use crate::error::StageError;
use crate::local::{self, LocalSources};
use crate::mask;
use std::io::Write;
use std::process::ExitCode;

#[derive(Debug)]
pub struct Produced {
    /// 完整入口字串（敏感，呼叫端輸出後須立即清零）。
    pub entry: String,
    pub diag: Diag,
}

/// 用指定的本機來源與認證器產出完整入口字串。
/// 會在回傳前把各池 grant 的暫存清零；回傳的 `entry` 由呼叫端負責清零。
pub fn produce<A: Authenticator>(src: &LocalSources, auth: &A) -> Result<Produced, StageError> {
    let mut diag = Diag::default();
    let session = auth.login(src, &mut diag)?;

    if !assemble::is_valid_role(&session.role_id) {
        return Err(StageError::login_failed("登入回應的角色 ID 格式不符"));
    }
    if !assemble::is_known_region(&session.region) {
        return Err(StageError::login_failed("登入回應的區域碼不在支援清單"));
    }
    diag.push(format!(
        "登入成功：角色 {}、區域 {}",
        mask::ident(&session.role_id),
        session.region
    ));

    let mut grants: Vec<PoolGrant> = Vec::new();
    for pool_id in auth.pools() {
        match auth.pool_grant(&session, &pool_id, &mut diag) {
            Ok(grant) => {
                diag.push(format!("卡池 {} 授權：已取得 {}", pool_id, mask::grant(&grant)));
                grants.push(PoolGrant { pool_id, grant });
            }
            Err(e) => {
                // 單池失敗即整體失敗；清零已取得的 grant 再回傳。
                zeroize_grants(&mut grants);
                return Err(e);
            }
        }
    }

    let entry = assemble::assemble(&session.role_id, &session.region, &grants);
    zeroize_grants(&mut grants);
    let entry = entry?;
    Ok(Produced { entry, diag })
}

fn zeroize_grants(grants: &mut [PoolGrant]) {
    for g in grants.iter_mut() {
        mask::zeroize_string(&mut g.grant);
    }
}

const HELP: &str = "\
白銀之城 一鍵本機取得入口字串
用法：
  silver-oneclick            取得完整入口字串，成功時於 stdout 輸出單行並清零記憶體
  silver-oneclick --check    只偵測本機來源是否就緒（不連線、不換 token）
  silver-oneclick --help     顯示本說明
說明：產物只走記憶體與 stdout 單行，不寫檔、不寫 log、不送第三方；僅認證階段打官方端點。";

/// 命令列進入點。
pub fn run_cli(args: Vec<String>) -> ExitCode {
    let check = args.iter().any(|a| a == "--check");
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("{HELP}");
        return ExitCode::SUCCESS;
    }

    // 階段一：本機來源。
    let src = match local::discover() {
        Ok(s) => s,
        Err(e) => return fail(e, &Diag::default()),
    };
    eprintln!("{}", src.diag());

    if check {
        // 深度本機探測：讀取並解密真實 onekey、讀 udid，全程不連網路、不輸出任何值。
        let mut diag = Diag::default();
        match crate::auth::probe_local(&src, &mut diag) {
            Ok(()) => {
                eprintln!("{}", diag.render());
                eprintln!("本機來源與登入狀態偵測完成（可供一鍵取得）。線上握手請用一鍵按鈕實跑驗證。");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}", diag.render());
                fail(e, &Diag::default())
            }
        }
    } else {
        run_full(src)
    }
}

fn run_full(src: LocalSources) -> ExitCode {

    // 階段二、三：官方登入握手 + 逐池授權 → 組裝。
    match produce(&src, &OfficialAuth::default()) {
        Ok(mut p) => {
            eprintln!("{}", p.diag.render());
            emit_entry(&mut p.entry);
            ExitCode::SUCCESS
        }
        Err(e) => fail(e, &Diag::default()),
    }
}

/// 把入口字串寫到 stdout（單行），flush 後立即清零。
fn emit_entry(entry: &mut String) {
    let stdout = std::io::stdout();
    let mut h = stdout.lock();
    let _ = h.write_all(entry.as_bytes());
    let _ = h.write_all(b"\n");
    let _ = h.flush();
    mask::zeroize_string(entry);
}

fn fail(e: StageError, diag: &Diag) -> ExitCode {
    let rendered = diag.render();
    if !rendered.is_empty() {
        eprintln!("{rendered}");
    }
    eprintln!("{e}");
    ExitCode::from(e.code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::testsupport::FakeAuth;
    use std::path::PathBuf;

    // 建一個最小的合成 LocalSources（路徑不需真的存在，produce 只傳給認證器）。
    fn fake_sources() -> LocalSources {
        let base = PathBuf::from(r"X:\fake\Saved");
        LocalSources {
            sdk_kv: base.join("HeSDKGlobal/Data/HeSDK"),
            kv_crc: base.join("HeSDKGlobal/Data/HeSDK.crc"),
            kv_master: base.join("HeSDKGlobal/Data/.kv_mk.bin"),
            device_code: base.join("HeSDKGlobal/DcData.json"),
            products_info: base.join("HeSDKGlobal/info"),
            launch_env: base.join("Env/LaunchEnv.ini"),
            saved_dir: base,
            region_hint: Some("asia".into()),
            env_hint: Some("release".into()),
        }
    }

    #[test]
    fn produce_full_pipeline_with_fake_auth() {
        let src = fake_sources();
        let p = produce(&src, &FakeAuth::default()).expect("假認證應跑完整條流程");
        // 2 固定欄位 + 5 池。
        assert_eq!(p.entry.split('|').count(), 2 + assemble::POOLS.len());
        assert!(p.entry.starts_with("123456789|976|"));
        assert!(p.entry.contains("2001:FAKEGRANT-2001"));
    }

    #[test]
    fn produce_rejects_bad_role_from_login() {
        let src = fake_sources();
        let auth = FakeAuth { role_id: "not-a-number".into(), region: "976".into() };
        let err = produce(&src, &auth).unwrap_err();
        assert_eq!(err.stage, crate::error::Stage::Login);
    }

    #[test]
    fn official_auth_fails_without_local_sources() {
        let src = fake_sources();
        // 以不存在的本機來源跑正式認證：應在本機階段就失敗（找不到登入狀態），不觸網。
        let err = produce(&src, &OfficialAuth::default()).unwrap_err();
        assert_eq!(err.stage, crate::error::Stage::Local);
        assert!(!err.msg.is_empty());
    }

    #[test]
    fn diag_contains_no_raw_role() {
        let src = fake_sources();
        let p = produce(&src, &FakeAuth::default()).unwrap();
        let d = p.diag.render();
        // 角色 ID 在診斷中應被遮蔽為長度描述，不出現原值。
        assert!(!d.contains("123456789"), "診斷不應洩漏角色 ID：{d}");
    }
}
