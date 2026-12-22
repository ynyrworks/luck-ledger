//! 握手所需的密碼學原語（純 Rust）。對應 beta1.ps1 的 SpHeCryptoV2 與簽章邏輯，
//! 為乾淨重實作：P-256 ECDH（共享金鑰 = SHA256(X)）、AES-256-GCM、AES-192-CBC、
//! SHA-256、MD5 簽章、base64 與 EscapeDataString 相容的百分比編碼。

use crate::error::{Stage, StageError};
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use p256::ecdh::EphemeralSecret;
use p256::elliptic_curve::sec1::{FromEncodedPoint, ToEncodedPoint};
use p256::{EncodedPoint, PublicKey};
use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};

const SPKI_P256_PREFIX: [u8; 27] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01, 0x06, 0x08, 0x2A,
    0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00, 0x04,
];

fn crypto_err(msg: &str) -> StageError {
    StageError::new(Stage::Login, 4, msg.to_string())
}

pub fn b64_encode(data: &[u8]) -> String {
    B64.encode(data)
}

pub fn b64_decode(s: &str) -> Result<Vec<u8>, StageError> {
    B64.decode(s.trim()).map_err(|_| crypto_err("官方回應 base64 解析失敗"))
}

pub fn to_hex(data: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(data.len() * 2);
    for &b in data {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xf) as usize] as char);
    }
    s
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

pub fn md5_hex(data: &[u8]) -> String {
    to_hex(&md5::Md5::digest(data))
}

/// 隨機 12-byte nonce（作業系統 CSPRNG）。
pub fn random_nonce() -> [u8; 12] {
    let mut n = [0u8; 12];
    OsRng.fill_bytes(&mut n);
    n
}

/// EscapeDataString 相容：未保留字元 A-Z a-z 0-9 - _ . ~ 原樣，其餘 %XX（大寫）。
pub fn escape_data(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push_str(&format!("{:02X}", b));
        }
    }
    out
}

pub struct EcdhSession {
    pub client_spki_b64: String,
    pub shared_key: [u8; 32],
}

/// 以伺服器 SPKI（base64, 91 bytes）建立一次性 ECDH 工作階段。
/// 共享金鑰 = SHA256(ECDH 共享點 X 座標)，與 .NET DeriveKeyMaterial(Hash=SHA256) 相同。
pub fn create_ecdh_session(server_spki_b64: &str) -> Result<EcdhSession, StageError> {
    let spki = b64_decode(server_spki_b64)?;
    if spki.len() != 91 {
        return Err(crypto_err("伺服器公鑰長度異常"));
    }
    let mut sec1 = Vec::with_capacity(65);
    sec1.push(0x04);
    sec1.extend_from_slice(&spki[27..91]);
    let ep = EncodedPoint::from_bytes(&sec1).map_err(|_| crypto_err("伺服器公鑰解析失敗"))?;
    let server_pk: PublicKey =
        Option::from(PublicKey::from_encoded_point(&ep)).ok_or_else(|| crypto_err("伺服器公鑰無效"))?;

    let sk = EphemeralSecret::random(&mut OsRng);
    let shared = sk.diffie_hellman(&server_pk);
    let shared_key = sha256(shared.raw_secret_bytes().as_slice());

    let client_ep = sk.public_key().to_encoded_point(false);
    let cb = client_ep.as_bytes(); // 0x04 || X || Y，共 65 bytes
    if cb.len() != 65 {
        return Err(crypto_err("本端公鑰編碼異常"));
    }
    let mut client_spki = Vec::with_capacity(91);
    client_spki.extend_from_slice(&SPKI_P256_PREFIX);
    client_spki.extend_from_slice(&cb[1..65]);
    Ok(EcdhSession { client_spki_b64: b64_encode(&client_spki), shared_key })
}

/// AES-256-GCM 封裝：回傳 nonce(12) || ciphertext || tag(16)。
pub fn aes_gcm_seal(key: &[u8; 32], nonce: &[u8; 12], plaintext: &[u8]) -> Result<Vec<u8>, StageError> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| crypto_err("AES 金鑰長度異常"))?;
    let ct = cipher
        .encrypt(Nonce::from_slice(nonce), plaintext)
        .map_err(|_| crypto_err("AES-GCM 加密失敗"))?;
    let mut out = Vec::with_capacity(12 + ct.len());
    out.extend_from_slice(nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// AES-256-GCM 解封：輸入 nonce(12) || ciphertext || tag(16)。
pub fn aes_gcm_open(key: &[u8; 32], data: &[u8]) -> Result<Vec<u8>, StageError> {
    if data.len() < 28 {
        return Err(crypto_err("官方回應密文過短"));
    }
    let nonce = &data[..12];
    let ct_tag = &data[12..];
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| crypto_err("AES 金鑰長度異常"))?;
    cipher
        .decrypt(Nonce::from_slice(nonce), ct_tag)
        .map_err(|_| crypto_err("官方回應解密失敗（金鑰或密文不符）"))
}

/// AES-192-CBC + PKCS7 解密（本機 onekey）。
pub fn aes192_cbc_decrypt(key: &[u8; 24], iv: &[u8; 16], ct: &[u8]) -> Result<Vec<u8>, StageError> {
    use cbc::cipher::block_padding::Pkcs7;
    use cbc::cipher::{BlockDecryptMut, KeyIvInit};
    let dec = cbc::Decryptor::<aes::Aes192>::new_from_slices(key, iv)
        .map_err(|_| StageError::local("本機登入資料金鑰長度異常"))?;
    let mut buf = ct.to_vec();
    let pt = dec
        .decrypt_padded_mut::<Pkcs7>(&mut buf)
        .map_err(|_| StageError::local("本機登入資料解密失敗（主金鑰或資料不符）"))?;
    Ok(pt.to_vec())
}

/// 由主金鑰推導 onekey 的 AES-192 金鑰與 IV：SHA256(mk) → hex，前 24 字元為金鑰、接 16 字元為 IV。
pub fn derive_onekey_key_iv(mk: &[u8]) -> ([u8; 24], [u8; 16]) {
    let hex = to_hex(&sha256(mk));
    let bytes = hex.as_bytes();
    let mut key = [0u8; 24];
    let mut iv = [0u8; 16];
    key.copy_from_slice(&bytes[0..24]);
    iv.copy_from_slice(&bytes[24..40]);
    (key, iv)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVER_PUB: &str =
        "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEkd8yy112w3su3dipez5r14KmsZ1U7Yz4lWB6KOwQgbSg5i2/c6c1qwPaVvNngZq5TNw6itYAlIn7U5MrLcT5GQ==";

    #[test]
    fn md5_known_vector() {
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    }

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            to_hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn escape_matches_escapedatastring() {
        assert_eq!(escape_data("a b+c/=~_.-"), "a%20b%2Bc%2F%3D~_.-");
        assert_eq!(escape_data("AZaz09"), "AZaz09");
    }

    #[test]
    fn aes_gcm_round_trip() {
        let key = [7u8; 32];
        let nonce = [3u8; 12];
        let sealed = aes_gcm_seal(&key, &nonce, b"hello world").unwrap();
        assert_eq!(&sealed[..12], &nonce);
        let opened = aes_gcm_open(&key, &sealed).unwrap();
        assert_eq!(opened, b"hello world");
    }

    #[test]
    fn aes_gcm_open_rejects_tamper() {
        let key = [1u8; 32];
        let nonce = [2u8; 12];
        let mut sealed = aes_gcm_seal(&key, &nonce, b"secret").unwrap();
        let n = sealed.len();
        sealed[n - 1] ^= 0xff; // 破壞 tag
        assert!(aes_gcm_open(&key, &sealed).is_err());
    }

    #[test]
    fn aes192_cbc_round_trip() {
        use cbc::cipher::block_padding::Pkcs7;
        use cbc::cipher::{BlockEncryptMut, KeyIvInit};
        let key = [9u8; 24];
        let iv = [5u8; 16];
        let msg = b"{\"channelToken\":\"x\"}";
        let ct = cbc::Encryptor::<aes::Aes192>::new_from_slices(&key, &iv)
            .unwrap()
            .encrypt_padded_vec_mut::<Pkcs7>(msg);
        let pt = aes192_cbc_decrypt(&key, &iv, &ct).unwrap();
        assert_eq!(pt, msg);
    }

    #[test]
    fn onekey_key_iv_shapes() {
        let (k, iv) = derive_onekey_key_iv(b"master-key-bytes");
        // 金鑰與 IV 皆為 SHA256 hex 的 ASCII 子字串。
        assert!(k.iter().all(|b| b.is_ascii_hexdigit()));
        assert!(iv.iter().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn ecdh_session_from_real_server_pub() {
        let s = create_ecdh_session(SERVER_PUB).unwrap();
        assert_eq!(s.shared_key.len(), 32);
        let spki = b64_decode(&s.client_spki_b64).unwrap();
        assert_eq!(spki.len(), 91);
        assert_eq!(&spki[..27], &SPKI_P256_PREFIX);
    }

    #[test]
    fn ecdh_two_sessions_differ() {
        // 一次性金鑰：兩次工作階段的本端公鑰應不同。
        let a = create_ecdh_session(SERVER_PUB).unwrap();
        let b = create_ecdh_session(SERVER_PUB).unwrap();
        assert_ne!(a.client_spki_b64, b.client_spki_b64);
    }
}
