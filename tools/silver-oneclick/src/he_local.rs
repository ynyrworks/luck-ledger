//! 本機登入狀態讀取：HeSDK 自訂 KV 容器（CRC32 + varint）解析，以及 onekey 的
//! DPAPI + AES-192-CBC 解密，取出 channelToken / heiToken 等欄位與角色/伺服器/使用者識別。
//! 對應 beta1.ps1 的 Read-HeKv / Read-KvString / Decrypt-HeOneKey（乾淨重實作）。
//!
//! 本模組只讀主人本機自己的遊戲資料，取出的 token 只放記憶體、用後清零，不寫檔、不寫 log。

use crate::error::StageError;
use crate::he_crypto;
use crate::mask;
use crate::win;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const ONEKEY: &str = "HeSDKAccount.HeSDKUserInfo_onekey";

fn u32le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// 讀一個 LEB128 無號 varint，推進 pos。
fn read_varint(bytes: &[u8], pos: &mut usize) -> u64 {
    let mut res: u64 = 0;
    let mut shift: u32 = 0;
    while *pos < bytes.len() {
        let b = bytes[*pos];
        *pos += 1;
        res |= ((b & 0x7F) as u64) << shift;
        shift += 7;
        if b < 0x80 {
            break;
        }
    }
    res
}

fn read_file(path: &Path) -> Result<Vec<u8>, StageError> {
    std::fs::read(path).map_err(|_| StageError::local(format!("無法讀取 {}", mask::path(path))))
}

/// 解析 HeSDK KV 容器 → 鍵值對。
fn read_he_kv(data_dir: &Path) -> Result<HashMap<String, Vec<u8>>, StageError> {
    let kv = read_file(&data_dir.join("HeSDK"))?;
    let crc = read_file(&data_dir.join("HeSDK.crc"))?;
    if crc.len() < 36 || kv.len() < 8 {
        return Err(StageError::local("本機登入資料結構異常（KV 檔過短）"));
    }
    let ver = u32le(&crc, 4);
    let mut size: u32 = 0;
    if ver >= 4 {
        let digest0 = u32le(&crc, 0);
        let sz28 = u32le(&crc, 28);
        let sz32 = u32le(&crc, 32);
        if sz28 > 0 && 4 + sz28 as usize <= kv.len() {
            if crc32(&kv[4..4 + sz28 as usize]) == digest0 {
                size = sz28;
            } else if sz32 > 0
                && crc.len() >= 40
                && 4 + sz32 as usize <= kv.len()
                && crc32(&kv[4..4 + sz32 as usize]) == u32le(&crc, 36)
            {
                size = sz32;
            } else {
                size = sz28;
            }
        } else if sz32 > 0 && 4 + sz32 as usize <= kv.len() {
            size = sz32;
        }
    } else {
        size = u32le(&kv, 0);
    }
    if size == 0 {
        size = kv.len().saturating_sub(4) as u32;
    }
    let end = std::cmp::min(kv.len(), 4 + size as usize);
    let mut pos = 4usize;
    let _ = read_varint(&kv, &mut pos); // 捨棄首個 varint（容器標頭）
    let mut items = HashMap::new();
    while pos < end {
        let kl = read_varint(&kv, &mut pos) as usize;
        if kl == 0 || kl > 300 || pos + kl > end {
            break;
        }
        let key = String::from_utf8_lossy(&kv[pos..pos + kl]).into_owned();
        pos += kl;
        let vl = read_varint(&kv, &mut pos) as usize;
        if pos + vl > end {
            break;
        }
        items.insert(key, kv[pos..pos + vl].to_vec());
        pos += vl;
    }
    Ok(items)
}

/// KV 值內的字串（varint 長度前綴 + UTF-8）。
fn read_kv_string(val: Option<&Vec<u8>>) -> String {
    let Some(val) = val else { return String::new() };
    if val.is_empty() {
        return String::new();
    }
    let mut pos = 0usize;
    let n = read_varint(val, &mut pos) as usize;
    if n == 0 || pos + n > val.len() {
        return String::new();
    }
    String::from_utf8_lossy(&val[pos..pos + n]).into_owned()
}

/// 解密 onekey → JSON。
fn decrypt_onekey(data_dir: &Path, onekey_val: &[u8]) -> Result<serde_json::Value, StageError> {
    let mk_enc = read_file(&data_dir.join(".kv_mk.bin"))?;
    let mut mk = win::dpapi_unprotect(&mk_enc)?;
    let (key, iv) = he_crypto::derive_onekey_key_iv(&mk);
    mask::zeroize(&mut mk);

    let b64 = read_kv_string(Some(&onekey_val.to_vec()));
    if b64.is_empty() {
        return Err(StageError::local("本機登入資料缺少 onekey 內容"));
    }
    let raw = he_crypto::b64_decode(&b64)
        .map_err(|_| StageError::local("本機登入資料 base64 異常"))?;
    let mut pt = he_crypto::aes192_cbc_decrypt(&key, &iv, &raw)?;
    let val: serde_json::Value = serde_json::from_slice(&pt)
        .map_err(|_| StageError::local("本機登入資料 JSON 解析失敗"))?;
    mask::zeroize(&mut pt);
    Ok(val)
}

/// 大小寫不敏感地從 JSON 物件取字串。
fn json_str(v: &serde_json::Value, keys: &[&str]) -> String {
    let Some(obj) = v.as_object() else { return String::new() };
    for want in keys {
        for (k, val) in obj {
            if k.eq_ignore_ascii_case(want) {
                if let Some(s) = val.as_str() {
                    if !s.is_empty() {
                        return s.to_string();
                    }
                }
            }
        }
    }
    String::new()
}

/// 本機登入狀態（敏感欄位用後清零）。
pub struct LocalLogin {
    pub channel_token: String,
    pub hei_token: String,
    pub channel_name: String,
    pub sdk_uid: String,
    pub kv_role_id: String,
    pub kv_world_id: String,
    pub kv_user_id: String,
    pub user_server_id: String,
    pub game_ver: String,
}

impl Drop for LocalLogin {
    fn drop(&mut self) {
        mask::zeroize_string(&mut self.channel_token);
        mask::zeroize_string(&mut self.hei_token);
    }
}

/// 從遊戲 Data 目錄讀取並解出本機登入狀態。
pub fn read_local_login(data_dir: &Path) -> Result<LocalLogin, StageError> {
    let items = read_he_kv(data_dir)?;
    let onekey = items
        .get(ONEKEY)
        .ok_or_else(|| StageError::local("本機找不到登入工作階段（onekey）；請在遊戲內登入一次。"))?;
    let user = decrypt_onekey(data_dir, onekey)?;

    let channel_token = json_str(&user, &["channelToken", "channel_token"]);
    let hei_token = json_str(&user, &["heiToken", "hei_token"]);
    if channel_token.is_empty() || hei_token.is_empty() {
        return Err(StageError::local("本機登入工作階段缺少必要欄位（ChannelToken/HeiToken）；請重新登入遊戲。"));
    }
    let channel_name = {
        let c = json_str(&user, &["channelName", "channel_name"]);
        if c.is_empty() { "email".to_string() } else { c }
    };
    let game_ver = {
        let v = read_kv_string(items.get("HeSDKMetaInfo.LastVersion"));
        if v.is_empty() { "1.0.1.0".to_string() } else { v }
    };
    Ok(LocalLogin {
        channel_token,
        hei_token,
        channel_name,
        sdk_uid: json_str(&user, &["sdkUid", "sdk_uid"]),
        kv_role_id: read_kv_string(items.get("HeSDKUserInfo.HeSDKGameRoleId")),
        kv_world_id: read_kv_string(items.get("HeSDKUserInfo.HeSDKGameServerId")),
        kv_user_id: read_kv_string(items.get("HeSDKUserInfo.HeSDKGameUserId")),
        user_server_id: json_str(&user, &["serverId", "server_id"]),
        game_ver,
    })
}

/// 遊戲 Data 目錄（HeSDKGlobal/Data）：由 sdk_kv 路徑推導。
pub fn data_dir_of(sdk_kv: &Path) -> PathBuf {
    sdk_kv.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_varint(out: &mut Vec<u8>, mut n: u64) {
        loop {
            let mut b = (n & 0x7f) as u8;
            n >>= 7;
            if n != 0 {
                b |= 0x80;
            }
            out.push(b);
            if n == 0 {
                break;
            }
        }
    }

    #[test]
    fn crc32_known_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn varint_round_trip() {
        for n in [0u64, 1, 127, 128, 300, 16384, 1_000_000] {
            let mut buf = Vec::new();
            put_varint(&mut buf, n);
            let mut pos = 0;
            assert_eq!(read_varint(&buf, &mut pos), n);
            assert_eq!(pos, buf.len());
        }
    }

    // 建一個 ver<4 的合成 KV（size=u32le(kv,0)），放兩個鍵值。
    fn make_kv(entries: &[(&str, &[u8])]) -> (Vec<u8>, Vec<u8>) {
        let mut body = Vec::new();
        put_varint(&mut body, 0); // 首個 varint（容器標頭，解析時捨棄）
        for (k, v) in entries {
            put_varint(&mut body, k.len() as u64);
            body.extend_from_slice(k.as_bytes());
            put_varint(&mut body, v.len() as u64);
            body.extend_from_slice(v);
        }
        let mut kv = Vec::new();
        kv.extend_from_slice(&(body.len() as u32).to_le_bytes());
        kv.extend_from_slice(&body);
        let crc = vec![0u8; 36]; // len>=36、ver=u32le(crc,4)=0 < 4
        (kv, crc)
    }

    fn kv_string_val(s: &str) -> Vec<u8> {
        let mut v = Vec::new();
        put_varint(&mut v, s.len() as u64);
        v.extend_from_slice(s.as_bytes());
        v
    }

    #[test]
    fn he_kv_parses_entries() {
        let dir = std::env::temp_dir().join(format!("sp-kv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let role = kv_string_val("987654321");
        let (kv, crc) = make_kv(&[
            ("HeSDKUserInfo.HeSDKGameRoleId", role.as_slice()),
            ("HeSDKUserInfo.HeSDKGameServerId", &kv_string_val("976")),
        ]);
        std::fs::write(dir.join("HeSDK"), &kv).unwrap();
        std::fs::write(dir.join("HeSDK.crc"), &crc).unwrap();
        let items = read_he_kv(&dir).unwrap();
        assert_eq!(read_kv_string(items.get("HeSDKUserInfo.HeSDKGameRoleId")), "987654321");
        assert_eq!(read_kv_string(items.get("HeSDKUserInfo.HeSDKGameServerId")), "976");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_str_case_insensitive() {
        let v: serde_json::Value = serde_json::json!({"ChannelToken":"T","heiToken":"H"});
        assert_eq!(json_str(&v, &["channelToken"]), "T");
        assert_eq!(json_str(&v, &["HeiToken"]), "H");
        assert_eq!(json_str(&v, &["missing"]), "");
    }
}
