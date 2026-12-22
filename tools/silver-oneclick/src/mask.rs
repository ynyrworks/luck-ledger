//! 遮蔽與記憶體清零工具。所有要輸出到 stderr 的識別資訊都先經這裡處理，
//! 確保永遠不洩漏完整路徑、裝置碼、UID、grant 等敏感值。

/// 以零覆寫緩衝區（volatile，避免被最佳化掉），用於敏感值用後清除。
pub fn zeroize(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        unsafe {
            std::ptr::write_volatile(b, 0u8);
        }
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// 清零並清空一個 String（用後呼叫）。
pub fn zeroize_string(s: &mut String) {
    // SAFETY：清零後立即清空長度，內容全為 0，不破壞 UTF-8 不變量的使用。
    unsafe {
        zeroize(s.as_bytes_mut());
    }
    s.clear();
}

/// 遮蔽路徑：只保留磁碟機代號與最後一段目錄／檔名，中間以 … 代替。
/// 例：`E:\SilverPalaceGamesGlobal\Silver Palace\SilverPalace\Saved\HeSDKGlobal\DcData.json`
///   → `E:\…\DcData.json`
pub fn path(p: &std::path::Path) -> String {
    let full = p.to_string_lossy();
    let drive = full
        .split(['\\', '/'])
        .next()
        .filter(|s| s.ends_with(':'))
        .map(|s| format!("{}\\", s))
        .unwrap_or_default();
    let last = p
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| full.clone().into_owned());
    format!("{}…\\{}", drive, last)
}

/// 遮蔽識別碼（UID、裝置碼等）：只透露長度，不透露內容。
pub fn ident(s: &str) -> String {
    format!("(長度 {} 的識別碼，已遮蔽)", s.chars().count())
}

/// 遮蔽授權值（grant / token）：只透露長度，不透露任何字元。
pub fn grant(s: &str) -> String {
    format!("(長度 {} 的授權，已遮蔽)", s.chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn zeroize_clears() {
        let mut v = vec![1u8, 2, 3, 4];
        zeroize(&mut v);
        assert_eq!(v, vec![0, 0, 0, 0]);
    }

    #[test]
    fn zeroize_string_clears() {
        let mut s = String::from("secret-token");
        zeroize_string(&mut s);
        assert!(s.is_empty());
    }

    #[test]
    fn path_masks_middle() {
        let m = path(Path::new(r"E:\A\B\C\DcData.json"));
        assert!(m.starts_with("E:\\"), "got {m}");
        assert!(m.ends_with("DcData.json"), "got {m}");
        assert!(!m.contains("\\A\\"), "should hide middle: {m}");
    }

    #[test]
    fn ident_hides_value() {
        let m = ident("1234567890");
        assert!(m.contains("10"));
        assert!(!m.contains("1234567890"));
    }
}
