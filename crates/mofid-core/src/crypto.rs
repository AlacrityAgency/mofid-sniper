use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use rand::RngCore;
use sha2::{Digest, Sha256};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("رمزنگاری با خطا مواجه شد")]
    Encrypt,
    #[error("رمزگشایی با خطا مواجه شد")]
    Decrypt,
    #[error("فرمت داده رمزنگاری‌شده نامعتبر است")]
    Encoding,
}

fn derive_key(seed: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"mofid-sniper-vault-v1:");
    hasher.update(seed.as_bytes());
    hasher.finalize().into()
}

pub fn encrypt_secret(key_seed: &str, plaintext: &str) -> Result<String, CryptoError> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }
    let key = derive_key(key_seed);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| CryptoError::Encrypt)?;
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ct = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|_| CryptoError::Encrypt)?;
    let mut combined = Vec::with_capacity(12 + ct.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ct);
    Ok(format!("enc:v1:{}", B64.encode(combined)))
}

pub fn decrypt_secret(key_seed: &str, stored: &str) -> Result<String, CryptoError> {
    if stored.is_empty() {
        return Ok(String::new());
    }
    let payload = stored
        .strip_prefix("enc:v1:")
        .ok_or(CryptoError::Encoding)?;
    let bytes = B64.decode(payload).map_err(|_| CryptoError::Encoding)?;
    if bytes.len() < 13 {
        return Err(CryptoError::Encoding);
    }
    let (nonce_bytes, ct) = bytes.split_at(12);
    let key = derive_key(key_seed);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| CryptoError::Decrypt)?;
    let pt = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ct)
        .map_err(|_| CryptoError::Decrypt)?;
    String::from_utf8(pt).map_err(|_| CryptoError::Encoding)
}

pub fn hash_password(password: &str) -> String {
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(b":mofid-sniper-pwd:");
    hasher.update(password.as_bytes());
    let digest = hasher.finalize();
    format!("sha256:{}:{}", B64.encode(salt), B64.encode(digest))
}

pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    let parts: Vec<&str> = stored_hash.split(':').collect();
    if parts.len() != 3 || parts[0] != "sha256" {
        return false;
    }
    let Ok(salt) = B64.decode(parts[1]) else {
        return false;
    };
    let Ok(expected) = B64.decode(parts[2]) else {
        return false;
    };
    let mut hasher = Sha256::new();
    hasher.update(&salt);
    hasher.update(b":mofid-sniper-pwd:");
    hasher.update(password.as_bytes());
    let digest = hasher.finalize();
    digest.as_slice() == expected.as_slice()
}

/// Strips any leaked Bearer JWT or Authorization token before logging or persisting diagnostics.
pub fn redact_secrets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = rest.to_ascii_lowercase().find("bearer ") {
        out.push_str(&rest[..idx]);
        out.push_str("Bearer [REDACTED]");
        let after = &rest[idx + 7..];
        let token_end = after
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',' || c == '}')
            .unwrap_or(after.len());
        rest = &after[token_end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_aes_gcm_roundtrip() {
        let seed = "vault-master-seed";
        let token = "eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.sample.sig";
        let enc = encrypt_secret(seed, token).unwrap();
        assert!(enc.starts_with("enc:v1:"));
        assert_ne!(enc, token);
        assert_eq!(decrypt_secret(seed, &enc).unwrap(), token);
    }

    #[test]
    fn test_password_hash_verify() {
        let h = hash_password("MyStrongPass!1405");
        assert!(verify_password("MyStrongPass!1405", &h));
        assert!(!verify_password("wrong", &h));
    }

    #[test]
    fn test_redact_bearer() {
        let raw = r#"{"Authorization":"Bearer eyJhbGciOi.secret.token","status":401}"#;
        let clean = redact_secrets(raw);
        assert!(!clean.contains("eyJhbGciOi"));
        assert!(clean.contains("Bearer [REDACTED]"));
    }
}
