//! 帳號 token 等同登入憑證：以 Windows DPAPI（目前使用者）加密後才寫入資料庫。
//! 與 Go 版相同（無額外 entropy、CRYPTPROTECT_UI_FORBIDDEN），所以 Go 版存的密文可直接沿用。

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let v = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
        unsafe {
            let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        }
        v
    }

    pub fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
        if plain.is_empty() {
            return Ok(vec![]);
        }
        let input = CRYPT_INTEGER_BLOB { cbData: plain.len() as u32, pbData: plain.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        unsafe { CryptProtectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }
            .map_err(|_| "無法以 Windows DPAPI 加密".to_string())?;
        Ok(take(out))
    }

    pub fn unprotect(enc: &[u8]) -> Result<Vec<u8>, String> {
        if enc.is_empty() {
            return Ok(vec![]);
        }
        let input = CRYPT_INTEGER_BLOB { cbData: enc.len() as u32, pbData: enc.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        unsafe { CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }
            .map_err(|_| "無法解密已保存的帳號 token（是否換了 Windows 使用者？）".to_string())?;
        Ok(take(out))
    }
}

#[cfg(windows)]
pub use imp::{protect, unprotect};

#[cfg(not(windows))]
pub fn protect(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("只支援 Windows".into())
}
#[cfg(not(windows))]
pub fn unprotect(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("只支援 Windows".into())
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn roundtrip() {
        let enc = super::protect(b"secret-token").unwrap();
        assert!(!enc.windows(6).any(|w| w == b"secret"));
        assert_eq!(super::unprotect(&enc).unwrap(), b"secret-token");
        assert!(super::protect(b"").unwrap().is_empty());
    }
}
