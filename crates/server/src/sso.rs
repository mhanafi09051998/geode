//! Shared GCloud HMAC-SHA256 SSO cookie (`gcloud_sso` on `.gcloud.my.id`).
//! Format: `gcloud_sso=<base64url(v1|email|exp)>.<hmac_sha256_hex>`
use base64::Engine;
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SSO_COOKIE: &str = "gcloud_sso";
pub const SSO_REMEMBER_TTL: i64 = 7 * 86_400;
pub const SSO_SHORT_TTL: i64 = 12 * 3600;

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn hmac_sha256_hex(secret: &[u8], msg: &[u8]) -> String {
    let mut key = [0u8; 64];
    if secret.len() > 64 {
        let h = Sha256::digest(secret);
        key[..32].copy_from_slice(&h);
    } else {
        key[..secret.len()].copy_from_slice(secret);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= key[i];
        opad[i] ^= key[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn mint_sso_cookie(secret: &str, domain: &str, email: &str, remember: bool) -> String {
    let ttl = if remember { SSO_REMEMBER_TTL } else { SSO_SHORT_TTL };
    let exp = now_secs() + ttl;
    let payload = format!("v1|{}|{exp}", email.trim().to_ascii_lowercase());
    let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload.as_bytes());
    let sig = hmac_sha256_hex(secret.as_bytes(), encoded.as_bytes());
    let max_age = if remember { format!("; Max-Age={SSO_REMEMBER_TTL}") } else { String::new() };
    let dom = if domain.trim().is_empty() { String::new() } else { format!("; Domain={}", domain.trim()) };
    format!("{SSO_COOKIE}={encoded}.{sig}{dom}; Path=/; HttpOnly; Secure; SameSite=Lax{max_age}")
}

pub fn clear_sso_cookie(domain: &str) -> String {
    let dom = if domain.trim().is_empty() { String::new() } else { format!("; Domain={}", domain.trim()) };
    format!("{SSO_COOKIE}={dom}; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age=0")
}

pub fn verify_sso_header(secret: &str, cookie_header: &str) -> Option<String> {
    if secret.trim().is_empty() {
        return None;
    }
    let raw = cookie_header
        .split(';')
        .find_map(|kv| kv.trim().strip_prefix("gcloud_sso="))?;
    let (encoded, sig_hex) = raw.split_once('.')?;
    let want = hmac_sha256_hex(secret.as_bytes(), encoded.as_bytes());
    if !ct_eq(sig_hex.as_bytes(), want.as_bytes()) {
        return None;
    }
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(encoded).ok()?;
    let payload = String::from_utf8(decoded).ok()?;
    let mut parts = payload.split('|');
    if parts.next()? != "v1" {
        return None;
    }
    let email = parts.next()?.trim().to_ascii_lowercase();
    let exp: i64 = parts.next()?.parse().ok()?;
    if exp <= now_secs() || !email.contains('@') {
        return None;
    }
    Some(email)
}
