use crate::state::{db_err, err, new_id, new_token, now_ts, ApiResult, AppState};
use argon2::{Algorithm, Argon2, Params, Version};
use axum::extract::{FromRequestParts, State};
use axum::http::header::{AUTHORIZATION, COOKIE, SET_COOKIE};
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use geode_shared::{PublicConfigResp, UserInfo, WebdavPasswordResp};
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};

pub const REMEMBER_TTL: i64 = 7 * 86_400;
pub const SHORT_TTL: i64 = 12 * 3600;

#[derive(Clone, Debug)]
pub struct AuthUser {
    pub id: String,
    pub email: String,
    pub name: String,
    pub is_admin: bool,
    pub quota_bytes: u64,
    pub created_at: i64,
}

pub fn hash_password(password: &str) -> Result<String, String> {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|e| e.to_string())?;
    let params = Params::new(19 * 1024, 2, 1, Some(32)).map_err(|e| e.to_string())?;
    let a2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = [0u8; 32];
    a2.hash_password_into(password.as_bytes(), &salt, &mut out)
        .map_err(|e| e.to_string())?;
    let b64 = base64::engine::general_purpose::STANDARD_NO_PAD;
    Ok(format!("a2id${}${}", b64.encode(salt), b64.encode(out)))
}

pub fn verify_password(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() != 3 || parts[0] != "a2id" {
        return false;
    }
    let b64 = base64::engine::general_purpose::STANDARD_NO_PAD;
    let (Ok(salt), Ok(want)) = (b64.decode(parts[1]), b64.decode(parts[2])) else {
        return false;
    };
    let Ok(params) = Params::new(19 * 1024, 2, 1, Some(32)) else {
        return false;
    };
    let a2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut got = [0u8; 32];
    if a2.hash_password_into(password.as_bytes(), &salt, &mut got).is_err() {
        return false;
    }
    constant_eq_bytes(&got, &want)
}

pub fn constant_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn token_hash(raw: &str) -> String {
    Sha256::digest(raw.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn user_info(conn: &Connection, data_dir: &std::path::Path, fallback_bytes: u64, u: &AuthUser) -> UserInfo {
    let (used_bytes, quota_bytes, _) = crate::perm::shared_storage_pool(conn, data_dir, fallback_bytes);
    UserInfo {
        id: u.id.clone(),
        email: u.email.clone(),
        name: u.name.clone(),
        is_admin: false,
        quota_bytes,
        used_bytes,
        created_at: u.created_at,
    }
}

pub fn find_or_create_user_by_email(
    conn: &Connection,
    email: &str,
    name: Option<&str>,
    default_quota: u64,
) -> Result<AuthUser, Response> {
    let em = email.trim().to_ascii_lowercase();
    let existing: Option<AuthUser> = conn
        .query_row(
            "SELECT id, email, name, quota_bytes, created_at FROM users WHERE lower(email) = ?1",
            [&em],
            |r| {
                Ok(AuthUser {
                    id: r.get(0)?,
                    email: r.get(1)?,
                    name: r.get(2)?,
                    is_admin: false,
                    quota_bytes: r.get::<_, i64>(3)?.max(0) as u64,
                    created_at: r.get(4)?,
                })
            },
        )
        .ok();
    if let Some(u) = existing {
        return Ok(u);
    }
    let id = new_id();
    let now = now_ts();
    let display = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| em.split('@').next().unwrap_or("User").to_string());
    conn.execute(
        "INSERT INTO users(id, email, name, password_hash, is_admin, quota_bytes, created_at)
         VALUES(?1, ?2, ?3, '', 0, ?4, ?5)",
        params![id, em, display, default_quota as i64, now],
    )
    .map_err(db_err)?;
    Ok(AuthUser { id, email: em, name: display, is_admin: false, quota_bytes: default_quota, created_at: now })
}

pub fn authenticate_parts(state: &AppState, parts: &Parts) -> Option<AuthUser> {
    let conn = state.db.lock().ok()?;
    if let Some(tok) = extract_token(parts)
        && let Some(u) = lookup_session(&conn, &tok)
    {
        return Some(u);
    }
    let secret = state.cfg.sso_secret.as_deref()?;
    let cookie_hdr = parts.headers.get(COOKIE)?.to_str().ok()?;
    let email = crate::sso::verify_sso_header(secret, cookie_hdr)?;
    find_or_create_user_by_email(&conn, &email, None, state.cfg.default_quota_bytes).ok()
}

pub fn authenticate_basic(conn: &Connection, auth_header: &str) -> Option<AuthUser> {
    let b64 = auth_header.strip_prefix("Basic ")?.trim();
    let decoded = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let pair = String::from_utf8(decoded).ok()?;
    let (email, pass) = pair.split_once(':')?;
    let row: (String, String, String, Option<String>, String, i64, i64, i64) = conn
        .query_row(
            "SELECT id, email, name, webdav_password_hash, password_hash, is_admin, quota_bytes, created_at
             FROM users WHERE lower(email) = lower(?1)",
            [email.trim()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
        )
        .ok()?;
    let valid = row.3.as_deref().is_some_and(|h| verify_password(pass, h))
        || (!row.4.is_empty() && verify_password(pass, &row.4));
    valid.then_some(AuthUser {
        id: row.0,
        email: row.1,
        name: row.2,
        is_admin: row.5 != 0,
        quota_bytes: row.6.max(0) as u64,
        created_at: row.7,
    })
}

pub fn lookup_session(conn: &Connection, token: &str) -> Option<AuthUser> {
    let th = token_hash(token);
    let now = now_ts();
    conn.query_row(
        "SELECT u.id, u.email, u.name, u.is_admin, u.quota_bytes, u.created_at
         FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ?1 AND s.expires_at > ?2",
        params![th, now],
        |r| {
            Ok(AuthUser {
                id: r.get(0)?,
                email: r.get(1)?,
                name: r.get(2)?,
                is_admin: r.get::<_, i64>(3)? != 0,
                quota_bytes: r.get::<_, i64>(4)?.max(0) as u64,
                created_at: r.get(5)?,
            })
        },
    )
    .ok()
}

pub fn extract_token(parts: &Parts) -> Option<String> {
    if let Some(auth) = parts.headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok())
        && let Some(tok) = auth.strip_prefix("Bearer ").map(str::trim)
            && !tok.is_empty() {
                return Some(tok.to_string());
            }
    if let Some(cookie) = parts.headers.get(COOKIE).and_then(|v| v.to_str().ok()) {
        for kv in cookie.split(';') {
            if let Some(v) = kv.trim().strip_prefix("geode_session=")
                && !v.is_empty() {
                    return Some(v.to_string());
                }
        }
    }
    if let Some(q) = parts.uri.query() {
        for kv in q.split('&') {
            if let Some(v) = kv.strip_prefix("token=")
                && !v.is_empty()
            {
                return Some(v.to_string());
            }
        }
    }
    None
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = Response;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        authenticate_parts(state, parts)
            .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "Authentication required"))
    }
}

pub fn session_cookie(public_url: &str, token: &str, remember: bool) -> String {
    let secure = if public_url.starts_with("https://") { "; Secure" } else { "" };
    let max_age = if remember { format!("; Max-Age={REMEMBER_TTL}") } else { String::new() };
    format!("geode_session={token}; Path=/; HttpOnly; SameSite=Lax{max_age}{secure}")
}

pub async fn public_config(State(st): State<AppState>) -> Json<PublicConfigResp> {
    let craft = &st.cfg.craft_dir;
    Json(PublicConfigResp {
        app_name: "Geode".into(),
        public_url: st.cfg.public_url.clone(),
        smtp_enabled: st.mailer.is_smtp(),
        wopi_enabled: st.cfg.wopi_url.is_some(),
        dev_otp_mode: st.mailer.is_dev_log(),
        craft_apps: geode_shared::CraftAppsInfo {
            wordcraft: craft.join("wordcraft/index.html").is_file(),
            gridcraft: craft.join("gridcraft/index.html").is_file(),
            deckcraft: craft.join("deckcraft/index.html").is_file(),
        },
    })
}

pub async fn logout(State(st): State<AppState>, parts: Parts) -> ApiResult<Response> {
    if let Some(tok) = extract_token(&parts) {
        let conn = st.db.lock().map_err(db_err)?;
        let _ = conn.execute("DELETE FROM sessions WHERE token_hash = ?1", [token_hash(&tok)]);
    }
    let mut resp = Json(serde_json::json!({ "ok": true })).into_response();
    resp.headers_mut().append(SET_COOKIE, "geode_session=; Path=/; HttpOnly; Max-Age=0".parse().unwrap());
    if let Some(dom) = st.cfg.sso_domain.as_deref() {
        resp.headers_mut().append(SET_COOKIE, crate::sso::clear_sso_cookie(dom).parse().unwrap());
    }
    Ok(resp)
}

pub async fn me(State(st): State<AppState>, user: AuthUser) -> ApiResult<Json<UserInfo>> {
    let conn = st.db.lock().map_err(db_err)?;
    Ok(Json(user_info(&conn, &st.cfg.data_dir, st.cfg.default_quota_bytes, &user)))
}

pub async fn create_webdav_password(State(st): State<AppState>, user: AuthUser) -> ApiResult<Json<WebdavPasswordResp>> {
    let raw = new_token();
    let app_pass: String = raw.chars().take(24).collect();
    let hash = hash_password(&app_pass).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let conn = st.db.lock().map_err(db_err)?;
    conn.execute("UPDATE users SET webdav_password_hash = ?1 WHERE id = ?2", params![hash, user.id]).map_err(db_err)?;
    let _ = new_id;
    Ok(Json(WebdavPasswordResp { email: user.email, password: app_pass }))
}
