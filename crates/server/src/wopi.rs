//! WOPI host endpoints for optional Collabora Online / OnlyOffice integration.
use crate::auth::constant_eq_bytes;
use crate::blobs;
use crate::db;
use crate::perm::log_activity;
use crate::state::{db_err, err, new_id, now_ts, ApiResult, AppState};
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use base64::Engine;
use rusqlite::params;
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
pub struct WopiQuery {
    pub access_token: Option<String>,
}

pub fn mint_wopi_token(secret: &[u8], node_id: &str, user_id: &str, can_write: bool) -> String {
    let exp = now_ts() + 3600;
    let payload = format!("{node_id}|{user_id}|{}|{exp}", u8::from(can_write));
    let mut h = Sha256::new();
    h.update(secret);
    h.update(payload.as_bytes());
    let sig: String = h.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!("{payload}|{sig}"))
}

fn verify_wopi_token(secret: &[u8], token: &str, want_node: &str) -> Option<(String, bool)> {
    let decoded = String::from_utf8(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(token).ok()?).ok()?;
    let parts: Vec<&str> = decoded.split('|').collect();
    if parts.len() != 5 || parts[0] != want_node {
        return None;
    }
    let exp: i64 = parts[3].parse().ok()?;
    if exp < now_ts() {
        return None;
    }
    let payload = format!("{}|{}|{}|{}", parts[0], parts[1], parts[2], parts[3]);
    let mut h = Sha256::new();
    h.update(secret);
    h.update(payload.as_bytes());
    let want_sig: String = h.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect();
    if !constant_eq_bytes(want_sig.as_bytes(), parts[4].as_bytes()) {
        return None;
    }
    Some((parts[1].to_string(), parts[2] == "1"))
}

pub async fn wopi_session(
    State(st): State<AppState>,
    user: crate::auth::AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let Some(base) = st.cfg.wopi_url.as_deref() else {
        return Err(err(StatusCode::NOT_FOUND, "WOPI office server is not configured"));
    };
    let can_write = {
        let conn = st.db.lock().map_err(db_err)?;
        let Some(role) = crate::perm::resolve_role(&conn, &user.id, &id) else {
            return Err(err(StatusCode::NOT_FOUND, "File not found"));
        };
        role.can_edit()
    };
    let tok = mint_wopi_token(st.wopi_secret.as_slice(), &id, &user.id, can_write);
    let src = format!("{}/wopi/files/{id}", st.cfg.public_url);
    Ok(Json(serde_json::json!({
        "wopi_url": base,
        "wopi_src": src,
        "access_token": tok,
        "can_write": can_write,
    })))
}

pub async fn wopi_check_file_info(State(st): State<AppState>, Path(id): Path<String>, Query(q): Query<WopiQuery>) -> ApiResult<Json<serde_json::Value>> {
    let tok = q.access_token.unwrap_or_default();
    let Some((user_id, can_write)) = verify_wopi_token(st.wopi_secret.as_slice(), &tok, &id) else {
        return Err(err(StatusCode::UNAUTHORIZED, "Invalid WOPI token"));
    };
    let conn = st.db.lock().map_err(db_err)?;
    let (name, size, owner_id, updated_at): (String, i64, String, i64) = conn
        .query_row("SELECT name, size, owner_id, updated_at FROM nodes WHERE id = ?1", [&id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map_err(|_| err(StatusCode::NOT_FOUND, "File not found"))?;
    let user_name: String = conn.query_row("SELECT name FROM users WHERE id = ?1", [&user_id], |r| r.get(0)).unwrap_or_else(|_| "User".into());
    Ok(Json(serde_json::json!({
        "BaseFileName": name,
        "OwnerId": owner_id,
        "Size": size.max(0),
        "UserId": user_id,
        "UserFriendlyName": user_name,
        "Version": updated_at.to_string(),
        "UserCanWrite": can_write,
        "SupportsUpdate": can_write,
    })))
}

pub async fn wopi_get_contents(State(st): State<AppState>, Path(id): Path<String>, Query(q): Query<WopiQuery>) -> ApiResult<Response> {
    let tok = q.access_token.unwrap_or_default();
    if verify_wopi_token(st.wopi_secret.as_slice(), &tok, &id).is_none() {
        return Err(err(StatusCode::UNAUTHORIZED, "Invalid WOPI token"));
    }
    let sha: Option<String> = {
        let conn = st.db.lock().map_err(db_err)?;
        conn.query_row("SELECT sha256 FROM nodes WHERE id = ?1", [&id], |r| r.get(0)).ok().flatten()
    };
    let Some(h) = sha else { return Err(err(StatusCode::NOT_FOUND, "Empty file")); };
    let data = blobs::read_all(&st.cfg.data_dir, &h).map_err(|_| err(StatusCode::NOT_FOUND, "Blob missing"))?;
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "application/octet-stream")
        .header(CONTENT_LENGTH, data.len().to_string())
        .body(Body::from(data))
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

pub async fn wopi_put_contents(State(st): State<AppState>, Path(id): Path<String>, Query(q): Query<WopiQuery>, body: Bytes) -> ApiResult<Json<serde_json::Value>> {
    let tok = q.access_token.unwrap_or_default();
    let Some((user_id, can_write)) = verify_wopi_token(st.wopi_secret.as_slice(), &tok, &id) else {
        return Err(err(StatusCode::UNAUTHORIZED, "Invalid WOPI token"));
    };
    if !can_write {
        return Err(err(StatusCode::FORBIDDEN, "Read-only WOPI session"));
    }
    let (hash, size) = blobs::store_bytes(&st.cfg.data_dir, &body).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let now = now_ts();
    let conn = st.db.lock().map_err(db_err)?;
    let name: String = conn.query_row("SELECT name FROM nodes WHERE id = ?1", [&id], |r| r.get(0)).map_err(|_| err(StatusCode::NOT_FOUND, "File not found"))?;
    let next_ver: i64 = conn.query_row("SELECT COALESCE(MAX(version_num), 0) + 1 FROM versions WHERE node_id = ?1", [&id], |r| r.get(0)).unwrap_or(1);
    conn.execute("UPDATE nodes SET sha256 = ?1, size = ?2, updated_at = ?3 WHERE id = ?4", params![hash, size as i64, now, id]).map_err(db_err)?;
    conn.execute(
        "INSERT INTO versions(id, node_id, version_num, sha256, size, author_id, created_at, note) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, 'WOPI edit')",
        params![new_id(), id, next_ver, hash, size as i64, user_id, now],
    ).map_err(db_err)?;
    let txt = String::from_utf8(body.to_vec()).unwrap_or_default();
    db::reindex_fts(&conn, &id, &name, &txt.chars().take(100_000).collect::<String>());
    log_activity(&conn, Some(&id), &name, &user_id, "wopi_edit", &format!("v{next_ver}"));
    Ok(Json(serde_json::json!({ "ok": true, "version": next_ver })))
}
