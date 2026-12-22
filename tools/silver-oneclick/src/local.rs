//! 本機來源定位與驗證。
//!
//! 只負責「找到並確認」遊戲／SDK 在本機保存的登入狀態、裝置碼與區域提示，
//! 以及把路徑交給 auth 階段使用。這裡**不讀取任何敏感值的內容**
//! （不解開加密 KV、不讀裝置碼字串），敏感值只有在 auth 真正換 token 時才會載入記憶體。
//!
//! 已在主人本機（唯讀）確認的來源結構（只記相對位置與格式，不含任何值）：
//!   <遊戲>/SilverPalace/Saved/
//!     HeSDKGlobal/Data/HeSDK          自訂二進位 KV 容器（容器標記含 "HeSDK"），存登入工作階段
//!     HeSDKGlobal/Data/.kv_mk.bin     上述 KV 的主金鑰
//!     HeSDKGlobal/DcData.json         裝置碼
//!     HeSDKGlobal/hesdk_windows_oversea_release_products_info   產品／區域資訊（加密）
//!     Env/LaunchEnv.ini               內含 LaunchEnv / LaunchRegion（純文字）

use crate::error::StageError;
use crate::mask;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct LocalSources {
    pub saved_dir: PathBuf,
    pub sdk_kv: PathBuf,
    pub kv_crc: PathBuf,
    pub kv_master: PathBuf,
    pub device_code: PathBuf,
    pub products_info: PathBuf,
    pub launch_env: PathBuf,
    /// LaunchEnv.ini 讀到的 LaunchRegion 原值（區域提示，非最終 region 數字碼）。
    pub region_hint: Option<String>,
    /// LaunchEnv.ini 讀到的 LaunchEnv 原值（環境提示）。
    pub env_hint: Option<String>,
}

/// 相對遊戲 Saved 根目錄的已知路徑。
fn paths_under(saved: &Path) -> LocalSources {
    let hesdk = saved.join("HeSDKGlobal");
    LocalSources {
        sdk_kv: hesdk.join("Data").join("HeSDK"),
        kv_crc: hesdk.join("Data").join("HeSDK.crc"),
        kv_master: hesdk.join("Data").join(".kv_mk.bin"),
        device_code: hesdk.join("DcData.json"),
        products_info: hesdk.join("hesdk_windows_oversea_release_products_info"),
        launch_env: saved.join("Env").join("LaunchEnv.ini"),
        saved_dir: saved.to_path_buf(),
        region_hint: None,
        env_hint: None,
    }
}

/// 判斷某個 Saved 目錄是否確實是白銀之城的（用 HeSDK KV 存在且容器標記相符）。
fn looks_like_saved(saved: &Path) -> bool {
    let kv = saved.join("HeSDKGlobal").join("Data").join("HeSDK");
    has_hesdk_magic(&kv)
}

/// 讀 HeSDK 檔頭前 64 bytes，確認含容器標記 "HeSDK"（標記非機密）。
fn has_hesdk_magic(kv: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(kv) else { return false };
    let mut head = [0u8; 64];
    let Ok(n) = f.read(&mut head) else { return false };
    head[..n].windows(5).any(|w| w == b"HeSDK")
}

/// 候選的遊戲 Saved 根目錄。允許用環境變數 `SILVER_SAVED_DIR` 覆寫（供測試或非典型安裝）。
fn candidate_saved_dirs() -> Vec<PathBuf> {
    if let Ok(dir) = std::env::var("SILVER_SAVED_DIR") {
        if !dir.trim().is_empty() {
            return vec![PathBuf::from(dir)];
        }
    }
    // 典型安裝版面：<磁碟>:\SilverPalaceGamesGlobal\Silver Palace\SilverPalace\Saved
    let tail = ["SilverPalaceGamesGlobal", "Silver Palace", "SilverPalace", "Saved"];
    let mut out = Vec::new();
    for d in b'A'..=b'Z' {
        let mut p = PathBuf::from(format!("{}:\\", d as char));
        for seg in tail {
            p.push(seg);
        }
        out.push(p);
    }
    out
}

/// 只取 LaunchEnv.ini 中的非機密提示（LaunchRegion / LaunchEnv）。
fn read_launch_hints(src: &mut LocalSources) {
    let Ok(text) = std::fs::read_to_string(&src.launch_env) else { return };
    for line in text.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("LaunchRegion=") {
            let v = v.trim();
            if !v.is_empty() {
                src.region_hint = Some(v.to_string());
            }
        } else if let Some(v) = line.strip_prefix("LaunchEnv=") {
            let v = v.trim();
            if !v.is_empty() {
                src.env_hint = Some(v.to_string());
            }
        }
    }
}

/// 定位並驗證本機來源。找不到遊戲安裝或缺少必要來源時回傳遮蔽後的錯誤。
pub fn discover() -> Result<LocalSources, StageError> {
    discover_in(candidate_saved_dirs())
}

/// 以指定的候選清單定位（供測試注入，避免改動行程環境變數）。
pub fn discover_in(candidates: Vec<PathBuf>) -> Result<LocalSources, StageError> {
    let saved = candidates
        .into_iter()
        .find(|p| looks_like_saved(p))
        .ok_or_else(|| {
            StageError::local(
                "找不到白銀之城的本機登入狀態（未偵測到遊戲 SDK 資料）。請先啟動遊戲並登入一次；\
                 若遊戲安裝在非典型位置，可設定環境變數 SILVER_SAVED_DIR 指向 ...\\SilverPalace\\Saved。",
            )
        })?;

    let mut src = paths_under(&saved);

    // 必要來源缺一不可（只檢查存在，不讀內容）。
    for (p, what) in [
        (&src.sdk_kv, "SDK 登入工作階段"),
        (&src.kv_crc, "SDK 校驗檔"),
        (&src.kv_master, "SDK 主金鑰"),
    ] {
        if !p.exists() {
            return Err(StageError::local(format!(
                "缺少{}（{}）。請先在遊戲內完整登入一次後再試。",
                what,
                mask::path(p)
            )));
        }
    }

    read_launch_hints(&mut src);
    Ok(src)
}

impl LocalSources {
    /// 產生遮蔽後的多行診斷（供 stderr），不含任何敏感值。
    pub fn diag(&self) -> String {
        let mut lines = Vec::new();
        lines.push(format!("遊戲 Saved：{}", mask::path(&self.saved_dir)));
        lines.push(format!(
            "SDK 登入工作階段：{}（容器標記相符）",
            mask::path(&self.sdk_kv)
        ));
        lines.push(format!("SDK 主金鑰：{}", mask::path(&self.kv_master)));
        lines.push(format!("裝置碼：{}", mask::path(&self.device_code)));
        lines.push(format!(
            "區域提示：{}",
            if self.region_hint.is_some() { "已讀到（LaunchRegion）" } else { "未讀到" }
        ));
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    // 建立一個合成的、去識別化的假 Saved 目錄（只放結構與無害位元組，不含任何真實值）。
    fn make_fake_saved(root: &Path, with_magic: bool, with_region: bool) -> PathBuf {
        let saved = root.join("Saved");
        let data = saved.join("HeSDKGlobal").join("Data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(saved.join("Env")).unwrap();

        let kv = data.join("HeSDK");
        let mut f = std::fs::File::create(&kv).unwrap();
        if with_magic {
            // 模擬實機觀察到的容器標記位置（前面有幾個位元組，標記含 "HeSDK"）。
            f.write_all(&[0, 0, 0, 0, 0x93, 0xde, 0x81, 0x01, 0x12, 0x48]).unwrap();
            f.write_all(b"HeSDKDC").unwrap();
            f.write_all(&[0u8; 16]).unwrap();
        } else {
            f.write_all(&[0u8; 32]).unwrap();
        }
        std::fs::write(data.join("HeSDK.crc"), [0u8; 36]).unwrap();
        std::fs::write(data.join(".kv_mk.bin"), [0u8; 8]).unwrap();
        std::fs::write(saved.join("HeSDKGlobal").join("DcData.json"), b"{}").unwrap();
        if with_region {
            std::fs::write(
                saved.join("Env").join("LaunchEnv.ini"),
                "LaunchEnv=release\r\nLaunchRegion=asia\r\n",
            )
            .unwrap();
        }
        saved
    }

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("sp-oneclick-test-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn discover_finds_valid_source() {
        let root = tmp("ok");
        let saved = make_fake_saved(&root, true, true);
        let src = discover_in(vec![saved]).expect("應找到合成來源");
        assert_eq!(src.region_hint.as_deref(), Some("asia"));
        assert!(src.diag().contains("容器標記相符"));
        assert!(!src.diag().contains("asia"), "診斷不應洩漏不必要內容");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn discover_rejects_dir_without_magic() {
        let root = tmp("nomagic");
        let saved = make_fake_saved(&root, false, false);
        assert!(discover_in(vec![saved]).is_err(), "沒有 HeSDK 容器標記不應視為有效來源");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn discover_reports_missing_crc() {
        let root = tmp("nocrc");
        let saved = make_fake_saved(&root, true, false);
        std::fs::remove_file(saved.join("HeSDKGlobal").join("Data").join("HeSDK.crc")).unwrap();
        let err = discover_in(vec![saved]).unwrap_err();
        assert_eq!(err.stage, Stage::Local);
        assert!(err.msg.contains("校驗檔"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn discover_skips_invalid_and_picks_valid() {
        let root = tmp("multi");
        let bad = make_fake_saved(&root.join("bad"), false, false);
        let good = make_fake_saved(&root.join("good"), true, true);
        let src = discover_in(vec![bad, good]).expect("應略過無效、選到有效");
        assert!(src.saved_dir.ends_with("Saved"));
        let _ = std::fs::remove_dir_all(&root);
    }

    use crate::error::Stage;
}
