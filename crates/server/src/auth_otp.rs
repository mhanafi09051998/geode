//! Passwordless Email OTP request & verify (auto-provisions user accounts on first sign-in).
use crate::auth::{constant_eq_bytes, session_cookie, token_hash, user_info, AuthUser, REMEMBER_TTL, SHORT_TTL};
use crate::state::{db_err, err, new_id, new_token, now_ts, ApiResult, AppState};
use axum::extract::State;
use axum::http::header::SET_COOKIE;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use geode_shared::{AuthResp, OtpRequestReq, OtpRequestResp, OtpVerifyReq};
use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};

const OTP_TTL: i64 = 600;
const OTP_MAX_ATTEMPTS: i64 = 5;
const OTP_RESEND_COOLDOWN: i64 = 30;

fn otp_hash(secret: &[u8], email: &str, code: &str) -> String {
    let mut h = Sha256::new();
    h.update(secret);
    h.update(b"geode-otp-v1");
    h.update((email.len() as u32).to_le_bytes());
    h.update(email.as_bytes());
    h.update(code.trim().as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn generate_otp() -> Result<String, String> {
    const LIMIT: u32 = u32::MAX - (u32::MAX % 1_000_000);
    loop {
        let mut b = [0u8; 4];
        getrandom::fill(&mut b).map_err(|e| e.to_string())?;
        let n = u32::from_le_bytes(b);
        if n < LIMIT {
            return Ok(format!("{:06}", n % 1_000_000));
        }
    }
}

fn valid_email(email: &str) -> bool {
    let Some((local, dom)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty() && dom.contains('.') && !email.contains(char::is_whitespace) && email.len() >= 5 && email.len() <= 254
}

pub async fn otp_request(State(st): State<AppState>, Json(req): Json<OtpRequestReq>) -> ApiResult<Json<OtpRequestResp>> {
    let email = req.email.trim().to_ascii_lowercase();
    if !valid_email(&email) {
        return Err(err(StatusCode::BAD_REQUEST, "Enter a valid email address"));
    }
    if !st.mailer.ready() {
        return Err(err(StatusCode::SERVICE_UNAVAILABLE, "Email delivery (SMTP) is not configured yet"));
    }
    let code = generate_otp().map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let hash = otp_hash(st.wopi_secret.as_slice(), &email, &code);
    let now = now_ts();
    {
        let conn = st.db.lock().map_err(db_err)?;
        if st.mailer.is_smtp()
            && let Ok(Some(last)) = conn
                .query_row("SELECT sent_at FROM otp_codes WHERE email = ?1", [&email], |r| r.get::<_, i64>(0))
                .optional()
            {
                let wait = OTP_RESEND_COOLDOWN - (now - last);
                if wait > 0 {
                    return Err(err(StatusCode::TOO_MANY_REQUESTS, format!("Please wait {wait}s before requesting a new code")));
                }
            }
        let _ = conn.execute("DELETE FROM otp_codes WHERE expires_at < ?1", [now]);
        conn.execute(
            "INSERT INTO otp_codes(email, code_hash, expires_at, attempts, sent_at) VALUES(?1, ?2, ?3, 0, ?4)
             ON CONFLICT(email) DO UPDATE SET code_hash = ?2, expires_at = ?3, attempts = 0, sent_at = ?4",
            params![email, hash, now + OTP_TTL, now],
        )
        .map_err(db_err)?;
    }
    if let Err(e) = st.mailer.send_otp(&email, &code).await {
        tracing::error!("OTP email delivery failed for {email}: {e}");
        return Err(err(StatusCode::BAD_GATEWAY, "Could not send verification email. Check SMTP settings."));
    }
    let dev_code = st.mailer.is_dev_log().then_some(code);
    Ok(Json(OtpRequestResp {
        ok: true,
        message: if dev_code.is_some() {
            "Dev OTP mode active: code returned below for local testing.".into()
        } else {
            format!("Verification code sent to {email}. Check your inbox or spam folder.")
        },
        dev_code,
    }))
}

pub async fn otp_verify(State(st): State<AppState>, Json(req): Json<OtpVerifyReq>) -> ApiResult<Response> {
    let email = req.email.trim().to_ascii_lowercase();
    let code = req.code.trim();
    if !valid_email(&email) || code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(err(StatusCode::BAD_REQUEST, "Enter your email and the 6-digit verification code"));
    }
    let want_hash = otp_hash(st.wopi_secret.as_slice(), &email, code);
    let now = now_ts();
    let tok = new_token();
    let th = token_hash(&tok);
    let user_out = {
        let conn = st.db.lock().map_err(db_err)?;
        let row: Option<(String, i64, i64)> = conn
            .query_row("SELECT code_hash, expires_at, attempts FROM otp_codes WHERE email = ?1", [&email], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()
            .map_err(db_err)?;
        let Some((stored_hash, expires_at, attempts)) = row else {
            return Err(err(StatusCode::UNAUTHORIZED, "Request a verification code first"));
        };
        if expires_at <= now || attempts >= OTP_MAX_ATTEMPTS {
            let _ = conn.execute("DELETE FROM otp_codes WHERE email = ?1", [&email]);
            return Err(err(StatusCode::UNAUTHORIZED, "Code expired. Request a new code."));
        }
        if !constant_eq_bytes(stored_hash.as_bytes(), want_hash.as_bytes()) {
            let next = attempts + 1;
            if next >= OTP_MAX_ATTEMPTS {
                let _ = conn.execute("DELETE FROM otp_codes WHERE email = ?1", [&email]);
                return Err(err(StatusCode::UNAUTHORIZED, "Too many attempts. Request a new code."));
            }
            let _ = conn.execute("UPDATE otp_codes SET attempts = ?1 WHERE email = ?2", params![next, email]);
            let left = OTP_MAX_ATTEMPTS - next;
            return Err(err(StatusCode::UNAUTHORIZED, format!("Incorrect code. {left} attempts remaining.")));
        }
        let _ = conn.execute("DELETE FROM otp_codes WHERE email = ?1", [&email]);

        let existing: Option<AuthUser> = conn
            .query_row(
                "SELECT id, email, name, is_admin, quota_bytes, created_at FROM users WHERE lower(email) = ?1",
                [&email],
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
            .optional()
            .map_err(db_err)?;

        let u = match existing {
            Some(u) => u,
            None => {
                let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0)).map_err(db_err)?;
                let is_admin = count == 0;
                let id = new_id();
                let display = req
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| email.split('@').next().unwrap_or("User").to_string());
                conn.execute(
                    "INSERT INTO users(id, email, name, password_hash, is_admin, quota_bytes, created_at)
                     VALUES(?1, ?2, ?3, '', ?4, ?5, ?6)",
                    params![id, email, display, i64::from(is_admin), st.cfg.default_quota_bytes as i64, now],
                )
                .map_err(db_err)?;
                AuthUser { id, email, name: display, is_admin, quota_bytes: st.cfg.default_quota_bytes, created_at: now }
            }
        };
        let ttl = if req.remember { REMEMBER_TTL } else { SHORT_TTL };
        conn.execute(
            "INSERT INTO sessions(token_hash, user_id, created_at, expires_at) VALUES(?1, ?2, ?3, ?4)",
            params![th, u.id, now, now + ttl],
        )
        .map_err(db_err)?;
        user_info(&conn, &u)
    };
    let mut resp = Json(AuthResp { token: tok.clone(), user: user_out }).into_response();
    resp.headers_mut().insert(SET_COOKIE, session_cookie(&st.cfg.public_url, &tok, req.remember).parse().unwrap());
    Ok(resp)
}
