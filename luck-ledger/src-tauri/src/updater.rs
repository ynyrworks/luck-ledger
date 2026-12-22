//! 程式自動更新。
//!
//! 來源只有 GitHub Releases 的 ynyrworks/luck-ledger：先讀 latest.json（版本、更新內容、各版本檔案的網址與簽章），
//! 有較新版本時由使用者按「更新並重新啟動」才下載。下載後用編進程式的公鑰驗證 minisign 簽章
//! （與 tauri signer 相容），簽章的可信註解必須寫著同一個檔名（檔名含版本號），避免拿舊版檔案冒充新版。
//!
//! 套用更新由「舊版程式的複本」在背景執行（--update-apply），主程式先結束：
//!   - 單一 exe：把新版寫到原位置（先寫暫存檔再換名），不會變成安裝版。
//!   - 安裝版：執行新版安裝檔（/S /UPDATE），裝回原資料夾。
//!
//! 然後啟動新版並等它回報畫面已就緒（--update-ready）。新版沒有就緒、提早結束或逾時，
//! 就把舊版放回去、資料庫還原成更新前的備份，再開回舊版並說明原因。
//!
//! 檢查更新的請求只有 GET latest.json 與檔案本身，不帶 UID、紀錄或裝置識別。

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const REPO: &str = "ynyrworks/luck-ledger";
pub const MANIFEST_URL: &str = "https://github.com/ynyrworks/luck-ledger/releases/latest/download/latest.json";
pub const ASSET_PREFIX: &str = "https://github.com/ynyrworks/luck-ledger/releases/download/";
pub const RELEASES_PAGE: &str = "https://github.com/ynyrworks/luck-ledger/releases";
/// 發佈用公鑰（tauri signer 格式：minisign 公鑰檔的 base64）。私鑰只存在發佈者電腦的 Windows 認證管理員。
pub const PUBKEY: &str = include_str!("../updater.pub");

pub const PLATFORM_INSTALLED: &str = "windows-x86_64";
pub const PLATFORM_PORTABLE: &str = "windows-x86_64-portable";
const MAX_MANIFEST: u64 = 256 * 1024;
const MAX_ASSET: u64 = 300 * 1024 * 1024;
/// 一天最多自動檢查一次
pub const CHECK_GAP_SECS: i64 = 24 * 3600;

/// 更新來源。正式版固定指向 GitHub；測試（--data-dir 隔離 + 本機位址）可改指向模擬伺服器與測試公鑰。
#[derive(Clone, Debug)]
pub struct Source {
    pub manifest: String,
    pub asset_prefix: String,
    pub pubkey: String,
    /// 只有測試來源允許 http://127.0.0.1
    pub local_test: bool,
}

impl Source {
    pub fn official() -> Source {
        Source { manifest: MANIFEST_URL.into(), asset_prefix: ASSET_PREFIX.into(), pubkey: PUBKEY.trim().into(), local_test: false }
    }

    /// 測試來源：base 必須是 http://127.0.0.1:埠，公鑰從檔案讀。
    pub fn test(base: &str, pubkey_file: &Path) -> Option<Source> {
        if !base.starts_with("http://127.0.0.1:") {
            return None;
        }
        let pk = std::fs::read_to_string(pubkey_file).ok()?;
        let b = base.trim_end_matches('/');
        Some(Source { manifest: format!("{b}/latest.json"), asset_prefix: format!("{b}/download/"), pubkey: pk.trim().into(), local_test: true })
    }
}

#[derive(Deserialize, Debug, Clone)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: String,
    #[serde(default)]
    pub platforms: std::collections::HashMap<String, Asset>,
}

#[derive(Deserialize, Serialize, Debug, Clone, PartialEq)]
pub struct Asset {
    pub url: String,
    pub signature: String,
}

/// 給前端看的新版資訊
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    pub version: String,
    pub current: String,
    pub notes: String,
    pub pub_date: String,
    /// portable（單一 exe）或 installed（安裝版）
    pub mode: String,
    #[serde(skip)]
    pub asset: Option<Asset>,
}

/// 只接受 x.y.z（可帶 v 開頭），不接受預先發行版。
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim().trim_start_matches('v');
    let mut it = s.split('.');
    let v = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    if it.next().is_some() {
        return None;
    }
    Some(v)
}

pub fn is_newer(remote: &str, current: &str) -> bool {
    match (parse_version(remote), parse_version(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

pub fn file_name_of(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or("")
}

/// 檢查清單裡的檔案網址：必須在指定儲存庫的 Releases 底下，檔名含版本號。
pub fn validate_asset(src: &Source, version: &str, a: &Asset) -> Result<(), String> {
    if !a.url.starts_with(&src.asset_prefix) {
        return Err("更新檔不是來自指定的儲存庫，已拒絕".into());
    }
    let name = file_name_of(&a.url);
    if name.is_empty() || !name.contains(&format!("_{version}_")) || !name.to_ascii_lowercase().ends_with(".exe") || name.contains("..") {
        return Err("更新檔名稱不符，已拒絕".into());
    }
    if a.signature.trim().is_empty() {
        return Err("更新檔沒有簽章，已拒絕".into());
    }
    Ok(())
}

/// 驗證 minisign 簽章，並確認簽章的可信註解（受簽章保護）寫的是同一個檔名與版本
/// （tauri signer sign --app-version 會寫 file:<檔名> 與 version:<版本>）。
pub fn verify_signature(data: &[u8], sig_b64: &str, pubkey_b64: &str, file_name: &str, version: &str) -> Result<(), String> {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let pk_text = b64.decode(pubkey_b64.trim()).ok().and_then(|b| String::from_utf8(b).ok()).ok_or("程式內的公鑰格式不對")?;
    let pk = minisign_verify::PublicKey::decode(&pk_text).map_err(|_| "程式內的公鑰格式不對".to_string())?;
    let sig_text = b64.decode(sig_b64.trim()).ok().and_then(|b| String::from_utf8(b).ok()).ok_or("簽章格式不對，已拒絕")?;
    let sig = minisign_verify::Signature::decode(&sig_text).map_err(|_| "簽章格式不對，已拒絕".to_string())?;
    pk.verify(data, &sig, false).map_err(|_| "簽章驗證失敗，更新檔可能遭竄改，已拒絕".to_string())?;
    let tc: Vec<&str> = sig.trusted_comment().split('\t').map(str::trim).collect();
    if !tc.contains(&format!("file:{file_name}").as_str()) {
        return Err("簽章對應的檔名不符，已拒絕".into());
    }
    if !tc.contains(&format!("version:{version}").as_str()) {
        return Err("簽章對應的版本不符，已拒絕".into());
    }
    Ok(())
}

pub fn client(src: &Source, current: &str, timeout: Duration) -> reqwest::blocking::Client {
    let local = src.local_test;
    reqwest::blocking::Client::builder()
        .user_agent(format!("LuckLedger-Updater/{current}"))
        .https_only(!local)
        .connect_timeout(Duration::from_secs(15))
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::custom(move |a| {
            if a.previous().len() >= 5 {
                a.error("轉址太多次")
            } else if a.url().scheme() != "https" && !local {
                a.error("只接受 HTTPS")
            } else {
                a.follow()
            }
        }))
        .build()
        .unwrap_or_default()
}

fn net_err(e: reqwest::Error) -> String {
    if e.is_timeout() {
        "連線逾時，請稍後再試".into()
    } else if e.is_connect() {
        "連不上更新伺服器（可能沒有網路）".into()
    } else {
        "連線失敗，請稍後再試".into()
    }
}

/// 讀 latest.json，回傳較新的版本（沒有較新版本時回傳 None）。
pub fn check(src: &Source, current: &str, mode: &str) -> Result<Option<Available>, String> {
    let c = client(src, current, Duration::from_secs(30));
    let resp = c.get(&src.manifest).send().map_err(net_err)?;
    if resp.status().as_u16() == 404 {
        return Ok(None); // 還沒有任何發佈
    }
    if !resp.status().is_success() {
        return Err(format!("更新伺服器回應錯誤（HTTP {}）", resp.status().as_u16()));
    }
    let mut body = vec![];
    resp.take(MAX_MANIFEST).read_to_end(&mut body).map_err(|_| "讀取更新資訊時連線中斷".to_string())?;
    let m: Manifest = serde_json::from_slice(&body).map_err(|_| "更新資訊格式不對".to_string())?;
    if parse_version(&m.version).is_none() {
        return Err("更新資訊的版本號格式不對".into());
    }
    if !is_newer(&m.version, current) {
        return Ok(None);
    }
    let key = if mode == "installed" { PLATFORM_INSTALLED } else { PLATFORM_PORTABLE };
    let a = m.platforms.get(key).cloned().ok_or("新版沒有提供這種安裝方式的更新檔")?;
    validate_asset(src, &m.version, &a)?;
    Ok(Some(Available { version: m.version.trim().trim_start_matches('v').into(), current: current.into(), notes: m.notes, pub_date: m.pub_date, mode: mode.into(), asset: Some(a) }))
}

/// 下載到 dest（先寫 .part，完成且大小相符才改名）。
pub fn download(src: &Source, current: &str, url: &str, dest: &Path, progress: &dyn Fn(u64, u64)) -> Result<Vec<u8>, String> {
    let c = client(src, current, Duration::from_secs(900));
    let mut resp = c.get(url).send().map_err(net_err)?;
    if !resp.status().is_success() {
        return Err(format!("下載失敗（HTTP {}）", resp.status().as_u16()));
    }
    let total = resp.content_length().unwrap_or(0);
    if total > MAX_ASSET {
        return Err("更新檔大小不合理，已拒絕".into());
    }
    let part = dest.with_extension("part");
    let _ = std::fs::remove_file(&part);
    let mut data = Vec::with_capacity(total as usize);
    let mut buf = vec![0u8; 64 * 1024];
    let mut last = Instant::now();
    loop {
        let n = match resp.read(&mut buf) {
            Ok(n) => n,
            Err(_) => return Err("下載中斷，請再試一次".into()),
        };
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        if data.len() as u64 > MAX_ASSET {
            return Err("更新檔大小不合理，已拒絕".into());
        }
        if last.elapsed() > Duration::from_millis(150) {
            last = Instant::now();
            progress(data.len() as u64, total);
        }
    }
    if total > 0 && data.len() as u64 != total {
        return Err("下載中斷，請再試一次".into());
    }
    progress(data.len() as u64, total.max(data.len() as u64));
    let mut f = std::fs::File::create(&part).map_err(|e| format!("無法寫入暫存的更新檔：{e}"))?;
    f.write_all(&data).and_then(|_| f.sync_all()).map_err(|e| format!("無法寫入暫存的更新檔：{e}"))?;
    drop(f);
    std::fs::rename(&part, dest).map_err(|e| format!("無法寫入暫存的更新檔：{e}"))?;
    Ok(data)
}

/// 單一 exe 還是安裝版：安裝版的資料夾裡有安裝程式留下的 uninstall.exe。
pub fn install_mode(exe: &Path) -> &'static str {
    match exe.parent() {
        Some(d) if d.join("uninstall.exe").is_file() => "installed",
        _ => "portable",
    }
}

/// 程式所在資料夾能不能寫入（換檔與安裝都要）。
pub fn can_write_dir(dir: &Path) -> bool {
    let p = dir.join(format!(".luckledger-write-test-{}", std::process::id()));
    let ok = std::fs::write(&p, b"x").is_ok();
    let _ = std::fs::remove_file(&p);
    ok
}

// ───────── 狀態檔（data_dir\update\state.json） ─────────

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateState {
    /// 上次自動檢查的時間（Unix 秒）
    pub last_check: i64,
    /// 使用者選「略過這一版」的版本
    pub skip: String,
}

/// 套用更新的結果，由背景程序寫入，下次啟動時顯示一次後刪除。
#[derive(Serialize, Deserialize, Default, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ApplyResult {
    pub ok: bool,
    pub from: String,
    pub to: String,
    pub message: String,
    pub notes: String,
}

pub fn update_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("update")
}

// ───────── 套用更新（在舊版複本裡執行） ─────────

/// 主程式交給背景程序的工作內容
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Plan {
    pub pid: u32,
    pub mode: String,
    /// 要更新的程式（單一 exe 的位置，或安裝版的主程式）
    pub target_exe: String,
    /// 已驗證簽章的新版檔案（單一 exe 或安裝檔）
    pub new_file: String,
    pub from: String,
    pub to: String,
    pub notes: String,
    /// 重新啟動時沿用的參數（不含更新用參數）
    pub args: Vec<String>,
    pub data_dir: String,
    pub db_file: String,
    pub db_backup: String,
    /// 新版畫面就緒時寫入的檔案
    pub ready_file: String,
    /// 等新版就緒的秒數
    pub ready_secs: u64,
}

fn log_line(data_dir: &Path, s: &str) {
    let p = update_dir(data_dir).join("update.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{} {s}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

fn retry<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut last = None;
    for _ in 0..40 {
        match f() {
            Ok(v) => return Ok(v),
            Err(e) => last = Some(e),
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(last.unwrap())
}

/// 把 src 換到 dst：先寫 dst.new 再換名（換名失敗會重試，避開防毒短暫鎖檔）。
fn replace_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    let tmp = dst.with_extension("exe.new");
    retry(|| std::fs::copy(src, &tmp).map(|_| ()))?;
    retry(|| std::fs::rename(&tmp, dst))
}

#[cfg(windows)]
fn wait_pid(pid: u32, secs: u64) -> bool {
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return true; // 已經結束
        };
        let r = WaitForSingleObject(h, (secs * 1000) as u32);
        let _ = CloseHandle(h);
        r == WAIT_OBJECT_0
    }
}

#[cfg(not(windows))]
fn wait_pid(_pid: u32, _secs: u64) -> bool {
    true
}

fn spawn_detached(exe: &Path, args: &[String]) -> std::io::Result<std::process::Child> {
    let mut c = std::process::Command::new(exe);
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0000_0200); // CREATE_NEW_PROCESS_GROUP
    }
    c.spawn()
}

/// 背景程序：等主程式結束 → 換檔或安裝 → 啟動新版等它就緒；失敗就回到舊版。回傳結束碼。
pub fn run_apply(plan_path: &Path) -> i32 {
    let Ok(raw) = std::fs::read(plan_path) else { return 2 };
    let Ok(p) = serde_json::from_slice::<Plan>(&raw) else { return 2 };
    let data_dir = PathBuf::from(&p.data_dir);
    let result_path = update_dir(&data_dir).join("result.json");
    let write_result = |ok: bool, message: &str| {
        let r = ApplyResult { ok, from: p.from.clone(), to: p.to.clone(), message: message.into(), notes: if ok { p.notes.clone() } else { String::new() } };
        let _ = std::fs::write(&result_path, serde_json::to_vec(&r).unwrap_or_default());
    };
    let target = PathBuf::from(&p.target_exe);
    let me = std::env::current_exe().unwrap_or_default();
    log_line(&data_dir, &format!("開始套用更新 {} → {}（{}）", p.from, p.to, p.mode));

    if !wait_pid(p.pid, 60) {
        log_line(&data_dir, "主程式沒有結束，放棄更新");
        write_result(false, "舊版程式沒有結束，沒有更新");
        return 3;
    }

    // 換上新版
    let swapped = if p.mode == "installed" {
        let dir = target.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        let st = std::process::Command::new(&p.new_file).args(["/S", "/UPDATE", &format!("/D={dir}")]).status();
        match st {
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(format!("安裝程式結束碼 {}", s.code().unwrap_or(-1))),
            Err(e) => Err(format!("無法執行安裝程式：{e}")),
        }
    } else {
        replace_file(Path::new(&p.new_file), &target).map_err(|e| format!("無法寫入新版：{e}"))
    };

    let failure = match swapped {
        Err(e) => Some(e),
        Ok(()) => {
            log_line(&data_dir, "已換上新版，啟動並等待就緒");
            let _ = std::fs::remove_file(&p.ready_file);
            // 先寫好「成功」讓新版一啟動就讀得到；之後失敗會改寫成失敗結果
            write_result(true, "");
            let mut args = p.args.clone();
            args.push("--update-ready".into());
            args.push(p.ready_file.clone());
            match spawn_detached(&target, &args) {
                Err(e) => Some(format!("無法啟動新版：{e}")),
                Ok(mut child) => {
                    let t0 = Instant::now();
                    loop {
                        if Path::new(&p.ready_file).is_file() {
                            break None;
                        }
                        if let Ok(Some(st)) = child.try_wait() {
                            break Some(format!("新版啟動後立刻結束（結束碼 {}）", st.code().unwrap_or(-1)));
                        }
                        if t0.elapsed() > Duration::from_secs(p.ready_secs.max(10)) {
                            let _ = child.kill();
                            let _ = child.wait();
                            break Some("新版在時限內沒有開啟畫面".into());
                        }
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
            }
        }
    };

    match failure {
        None => {
            log_line(&data_dir, "更新完成");
            let _ = std::fs::remove_file(&p.ready_file);
            let _ = std::fs::remove_file(&p.new_file);
            0
        }
        Some(why) => {
            log_line(&data_dir, &format!("更新失敗：{why}；回到舊版"));
            // 放回舊版：這個背景程序本身就是舊版的複本
            let restored = replace_file(&me, &target);
            // 資料庫還原成更新前的備份（新版可能已經改過格式）
            if !p.db_backup.is_empty() && Path::new(&p.db_backup).is_file() {
                let db = PathBuf::from(&p.db_file);
                for ext in ["db-wal", "db-shm"] {
                    let _ = std::fs::remove_file(db.with_extension(ext));
                }
                if retry(|| std::fs::copy(&p.db_backup, &db).map(|_| ())).is_err() {
                    log_line(&data_dir, "資料庫還原失敗，備份仍保留在 backup 資料夾");
                }
            }
            let _ = std::fs::remove_file(&p.new_file);
            let msg = match restored {
                Ok(()) => format!("{why}。已回到 {}，紀錄都還在。", p.from),
                Err(e) => format!("{why}。放回舊版時也失敗（{e}），請到下載頁重新下載。"),
            };
            write_result(false, &msg);
            let _ = spawn_detached(&target, &p.args);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 測試用金鑰（只用在這裡，不是發佈金鑰）：tauri signer generate 產生，簽的是 b"hello luckledger"。
    const TEST_PUB: &str = include_str!("../tests/updater/test.pub");
    const TEST_SIG: &str = include_str!("../tests/updater/LuckLedger_9.9.9_x64_portable.exe.sig");
    const TEST_FILE: &str = "LuckLedger_9.9.9_x64_portable.exe";
    const TEST_DATA: &[u8] = b"hello luckledger";

    #[test]
    fn versions() {
        assert_eq!(parse_version("0.2.3"), Some((0, 2, 3)));
        assert_eq!(parse_version("v1.10.0"), Some((1, 10, 0)));
        assert_eq!(parse_version("0.2.3-beta"), None);
        assert_eq!(parse_version("0.2"), None);
        assert!(is_newer("0.2.3", "0.2.2"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(!is_newer("0.2.2", "0.2.2"));
        assert!(!is_newer("0.2.1", "0.2.2"), "較舊版本不更新");
        assert!(!is_newer("x", "0.2.2"));
    }

    #[test]
    fn official_key_is_valid() {
        use base64::Engine;
        let t = String::from_utf8(base64::engine::general_purpose::STANDARD.decode(PUBKEY.trim()).unwrap()).unwrap();
        assert!(minisign_verify::PublicKey::decode(&t).is_ok());
        assert!(MANIFEST_URL.starts_with("https://github.com/ynyrworks/luck-ledger/"));
    }

    #[test]
    fn asset_must_come_from_repo() {
        let src = Source::official();
        let ok = Asset { url: format!("{ASSET_PREFIX}v0.2.3/LuckLedger_0.2.3_x64_portable.exe"), signature: "s".into() };
        assert!(validate_asset(&src, "0.2.3", &ok).is_ok());
        let other = Asset { url: "https://github.com/someone/luck-ledger/releases/download/v0.2.3/LuckLedger_0.2.3_x64_portable.exe".into(), ..ok.clone() };
        assert!(validate_asset(&src, "0.2.3", &other).is_err());
        let http = Asset { url: ok.url.replace("https://", "http://"), ..ok.clone() };
        assert!(validate_asset(&src, "0.2.3", &http).is_err());
        let wrong_ver = Asset { url: format!("{ASSET_PREFIX}v0.2.3/LuckLedger_0.2.1_x64_portable.exe"), ..ok.clone() };
        assert!(validate_asset(&src, "0.2.3", &wrong_ver).is_err());
        let no_sig = Asset { signature: " ".into(), ..ok };
        assert!(validate_asset(&src, "0.2.3", &no_sig).is_err());
    }

    #[test]
    fn signature_checks() {
        assert!(verify_signature(TEST_DATA, TEST_SIG, TEST_PUB, TEST_FILE, "9.9.9").is_ok());
        // 內容被改
        assert!(verify_signature(b"hello luckledgeR", TEST_SIG, TEST_PUB, TEST_FILE, "9.9.9").unwrap_err().contains("竄改"));
        // 用別把鑰匙（正式公鑰）驗
        assert!(verify_signature(TEST_DATA, TEST_SIG, PUBKEY, TEST_FILE, "9.9.9").is_err());
        // 同一份簽章拿去冒充別的檔名或版本（例如舊版檔案當新版）
        assert!(verify_signature(TEST_DATA, TEST_SIG, TEST_PUB, "LuckLedger_9.9.10_x64_portable.exe", "9.9.9").unwrap_err().contains("檔名"));
        assert!(verify_signature(TEST_DATA, TEST_SIG, TEST_PUB, TEST_FILE, "9.9.10").unwrap_err().contains("版本"));
        assert!(verify_signature(TEST_DATA, "not base64", TEST_PUB, TEST_FILE, "9.9.9").is_err());
    }

    #[test]
    fn test_source_only_local() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("k.pub");
        std::fs::write(&f, TEST_PUB).unwrap();
        assert!(Source::test("https://evil.example", &f).is_none());
        let s = Source::test("http://127.0.0.1:9/", &f).unwrap();
        assert_eq!(s.manifest, "http://127.0.0.1:9/latest.json");
        assert!(s.local_test);
        assert!(!Source::official().local_test);
    }

    #[test]
    fn mode_detection() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("LuckLedger.exe");
        assert_eq!(install_mode(&exe), "portable");
        std::fs::write(d.path().join("uninstall.exe"), b"").unwrap();
        assert_eq!(install_mode(&exe), "installed");
        assert!(can_write_dir(d.path()));
    }
}
