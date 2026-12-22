//! Windows 系統 FFI：DPAPI 解密、登錄讀取 DeviceUDID、WinHTTP（走系統 schannel TLS）。
//! 不引入第三方 TLS/網路 crate；只打官方端點、不使用環境代理、不跟隨跨主機轉址。

#![allow(non_snake_case, non_camel_case_types)]

use crate::error::StageError;
use std::ffi::c_void;

#[allow(clippy::upper_case_acronyms)]
type BOOL = i32;
#[allow(clippy::upper_case_acronyms)]
type HINTERNET = *mut c_void;
#[allow(clippy::upper_case_acronyms)]
type HKEY = *mut c_void;

#[repr(C)]
struct DATA_BLOB {
    cbData: u32,
    pbData: *mut u8,
}

#[link(name = "crypt32")]
extern "system" {
    fn CryptUnprotectData(
        pDataIn: *const DATA_BLOB,
        ppszDataDescr: *mut *mut u16,
        pOptionalEntropy: *const DATA_BLOB,
        pvReserved: *mut c_void,
        pPromptStruct: *mut c_void,
        dwFlags: u32,
        pDataOut: *mut DATA_BLOB,
    ) -> BOOL;
}

#[link(name = "kernel32")]
extern "system" {
    fn LocalFree(hMem: *mut c_void) -> *mut c_void;
}

#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(
        hkey: HKEY,
        lpSubKey: *const u16,
        lpValue: *const u16,
        dwFlags: u32,
        pdwType: *mut u32,
        pvData: *mut c_void,
        pcbData: *mut u32,
    ) -> i32;
}

#[link(name = "winhttp")]
extern "system" {
    fn WinHttpOpen(
        pszAgentW: *const u16,
        dwAccessType: u32,
        pszProxyW: *const u16,
        pszProxyBypassW: *const u16,
        dwFlags: u32,
    ) -> HINTERNET;
    fn WinHttpConnect(
        hSession: HINTERNET,
        pswzServerName: *const u16,
        nServerPort: u16,
        dwReserved: u32,
    ) -> HINTERNET;
    fn WinHttpOpenRequest(
        hConnect: HINTERNET,
        pwszVerb: *const u16,
        pwszObjectName: *const u16,
        pwszVersion: *const u16,
        pwszReferrer: *const u16,
        ppwszAcceptTypes: *const *const u16,
        dwFlags: u32,
    ) -> HINTERNET;
    fn WinHttpSetTimeouts(
        hInternet: HINTERNET,
        nResolveTimeout: i32,
        nConnectTimeout: i32,
        nSendTimeout: i32,
        nReceiveTimeout: i32,
    ) -> BOOL;
    fn WinHttpAddRequestHeaders(
        hRequest: HINTERNET,
        lpszHeaders: *const u16,
        dwHeadersLength: u32,
        dwModifiers: u32,
    ) -> BOOL;
    fn WinHttpSendRequest(
        hRequest: HINTERNET,
        lpszHeaders: *const u16,
        dwHeadersLength: u32,
        lpOptional: *const c_void,
        dwOptionalLength: u32,
        dwTotalLength: u32,
        dwContext: usize,
    ) -> BOOL;
    fn WinHttpReceiveResponse(hRequest: HINTERNET, lpReserved: *mut c_void) -> BOOL;
    fn WinHttpQueryHeaders(
        hRequest: HINTERNET,
        dwInfoLevel: u32,
        pwszName: *const u16,
        lpBuffer: *mut c_void,
        lpdwBufferLength: *mut u32,
        lpdwIndex: *mut u32,
    ) -> BOOL;
    fn WinHttpReadData(
        hRequest: HINTERNET,
        lpBuffer: *mut c_void,
        dwNumberOfBytesToRead: u32,
        lpdwNumberOfBytesRead: *mut u32,
    ) -> BOOL;
    fn WinHttpCloseHandle(hInternet: HINTERNET) -> BOOL;
}

const WINHTTP_ACCESS_TYPE_NO_PROXY: u32 = 1;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_ADDREQ_FLAG_ADD: u32 = 0x2000_0000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
const RRF_RT_REG_SZ: u32 = 0x0000_0002;
const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// DPAPI 解密（CurrentUser 範圍）。輸出為解出的位元組（敏感，呼叫端用後清零）。
pub fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, StageError> {
    let mut input = data.to_vec();
    let blob_in = DATA_BLOB { cbData: input.len() as u32, pbData: input.as_mut_ptr() };
    let mut blob_out = DATA_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let ok = unsafe {
        CryptUnprotectData(
            &blob_in,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut blob_out,
        )
    };
    crate::mask::zeroize(&mut input);
    if ok == 0 || blob_out.pbData.is_null() {
        return Err(StageError::new(
            crate::error::Stage::Local,
            2,
            "無法解開本機登入主金鑰（DPAPI）；請確認以同一 Windows 使用者執行，且遊戲曾在此登入。",
        ));
    }
    let out = unsafe { std::slice::from_raw_parts(blob_out.pbData, blob_out.cbData as usize).to_vec() };
    unsafe {
        LocalFree(blob_out.pbData as *mut c_void);
    }
    Ok(out)
}

/// 讀 DeviceUDID（啟動器登錄鍵）。回傳字串（非金鑰，但輸出時仍遮蔽）。
pub fn device_udid() -> Option<String> {
    const HKLM: usize = 0x8000_0002;
    const HKCU: usize = 0x8000_0001;
    let targets: [(usize, &str); 3] = [
        (HKLM, r"Software\Happyelements\SilverPalaceLauncherGlobal"),
        (HKCU, r"Software\Happyelements\SilverPalaceLauncherGlobal"),
        (HKLM, r"Software\WOW6432Node\Happyelements\SilverPalaceLauncherGlobal"),
    ];
    for (hive, sub) in targets {
        if let Some(v) = reg_get_sz(hive as HKEY, sub, "DeviceUDID") {
            let v = v.trim().to_string();
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    None
}

fn reg_get_sz(hive: HKEY, sub: &str, value: &str) -> Option<String> {
    let sub_w = wide(sub);
    let val_w = wide(value);
    let mut cb: u32 = 0;
    // 先取大小。
    let st = unsafe {
        RegGetValueW(
            hive,
            sub_w.as_ptr(),
            val_w.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut cb,
        )
    };
    if st != 0 || cb == 0 || cb > 1 << 16 {
        return None;
    }
    let mut buf = vec![0u8; cb as usize];
    let st = unsafe {
        RegGetValueW(
            hive,
            sub_w.as_ptr(),
            val_w.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut c_void,
            &mut cb,
        )
    };
    if st != 0 {
        return None;
    }
    // cb 為位元組數，含結尾 NUL。轉為 UTF-16。
    let n = (cb as usize) / 2;
    let u16s: Vec<u16> = buf
        .as_chunks::<2>()
        .0
        .iter()
        .take(n)
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&c| c != 0)
        .collect();
    Some(String::from_utf16_lossy(&u16s))
}

/// 一個 HTTPS 回應：狀態碼與本文位元組。
pub struct HttpResponse {
    pub status: u32,
    pub body: Vec<u8>,
}

struct Handle(HINTERNET);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

/// 以 WinHTTP 發一個 HTTPS 請求（不使用代理、不跟隨轉址預設行為由上層判讀）。
/// verb：POST/GET。host：主機名。path_and_query：以 / 起始的物件名（含查詢）。
/// headers：額外標頭（"K: V"），body：POST 本文（GET 傳空）。
pub fn https_request(
    verb: &str,
    host: &str,
    path_and_query: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout_ms: i32,
) -> Result<HttpResponse, StageError> {
    let net_err = |_m: &str| StageError::new(crate::error::Stage::Login, 4, "官方端點連線失敗或逾時");
    let agent = wide("silver-oneclick");
    let session = Handle(unsafe {
        WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_NO_PROXY, std::ptr::null(), std::ptr::null(), 0)
    });
    if session.0.is_null() {
        return Err(net_err("open"));
    }
    unsafe {
        WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
    }
    let host_w = wide(host);
    let conn = Handle(unsafe { WinHttpConnect(session.0, host_w.as_ptr(), 443, 0) });
    if conn.0.is_null() {
        return Err(net_err("connect"));
    }
    let verb_w = wide(verb);
    let obj_w = wide(path_and_query);
    let req = Handle(unsafe {
        WinHttpOpenRequest(
            conn.0,
            verb_w.as_ptr(),
            obj_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    });
    if req.0.is_null() {
        return Err(net_err("openreq"));
    }
    if !headers.is_empty() {
        let joined: String = headers
            .iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect::<Vec<_>>()
            .join("\r\n");
        let hw = wide(&joined);
        unsafe {
            WinHttpAddRequestHeaders(req.0, hw.as_ptr(), u32::MAX, WINHTTP_ADDREQ_FLAG_ADD);
        }
    }
    let ok = unsafe {
        WinHttpSendRequest(
            req.0,
            std::ptr::null(),
            0,
            if body.is_empty() { std::ptr::null() } else { body.as_ptr() as *const c_void },
            body.len() as u32,
            body.len() as u32,
            0,
        )
    };
    if ok == 0 {
        return Err(net_err("send"));
    }
    if unsafe { WinHttpReceiveResponse(req.0, std::ptr::null_mut()) } == 0 {
        return Err(net_err("recv"));
    }
    // 狀態碼。
    let mut status: u32 = 0;
    let mut len: u32 = 4;
    unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status as *mut u32 as *mut c_void,
            &mut len,
            std::ptr::null_mut(),
        );
    }
    // 讀本文（上限 4 MiB）。
    let mut out: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let mut read: u32 = 0;
        let ok = unsafe {
            WinHttpReadData(req.0, chunk.as_mut_ptr() as *mut c_void, chunk.len() as u32, &mut read)
        };
        if ok == 0 {
            return Err(net_err("read"));
        }
        if read == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..read as usize]);
        if out.len() > 4 << 20 {
            break;
        }
    }
    Ok(HttpResponse { status, body: out })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_is_nul_terminated() {
        let w = wide("ab");
        assert_eq!(w, vec![0x61, 0x62, 0]);
    }
}
