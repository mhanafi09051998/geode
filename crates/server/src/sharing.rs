//! Granular user ACL shares, password/expiry public links, and Shared Drives.
use crate::auth::{hash_password, verify_password, AuthUser};
use crate::files_dl::{serve_blob_response, zip_folder_bytes};
use crate::perm::{drive_role, log_activity, resolve_role};
use crate::state::{db_err, err, new_id, new_token, now_ts, ApiResult, AppState};
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::Json;
use geode_shared::{
    classify_kind, AddDriveMemberReq, CreateLinkReq, CreateSharedDriveReq, LinkAccessReq,
    PublicLink, PublicLinkInfoResp, Role, ShareGrant, ShareUserReq, SharedDrive, SharedDriveMember,
};
use rusqlite::{params, Connection};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct PublicDownloadQuery {
    pub password: Option<String>,
    pub inline: Option<u8>,
}

pub fn list_shares_inner(conn: &Connection, node_id: &str) -> Vec<ShareGrant> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT s.id, s.node_id, s.target_user_id, u.email, u.name, s.role, s.created_at
         FROM shares s JOIN users u ON u.id = s.target_user_id WHERE s.node_id = ?1 ORDER BY s.created_at DESC",
    ) else {
        return vec![];
    };
    stmt.query_map([node_id], |r| {
        Ok(ShareGrant {
            id: r.get(0)?,
            node_id: r.get(1)?,
            user_id: r.get(2)?,
            email: r.get(3)?,
            name: r.get(4)?,
            role: Role::parse(&r.get::<_, String>(5)?),
            created_at: r.get(6)?,
        })
    })
    .map(|it| it.flatten().collect())
    .unwrap_or_default()
}

pub fn list_links_inner(conn: &Connection, node_id: &str) -> Vec<PublicLink> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT token, node_id, role, password_hash, allow_download, expires_at, created_at
         FROM public_links WHERE node_id = ?1 ORDER BY created_at DESC",
    ) else {
        return vec![];
    };
    stmt.query_map([node_id], |r| {
        Ok(PublicLink {
            token: r.get(0)?,
            node_id: r.get(1)?,
            role: Role::parse(&r.get::<_, String>(2)?),
            has_password: r.get::<_, Option<String>>(3)?.is_some(),
            allow_download: r.get::<_, i64>(4)? != 0,
            expires_at: r.get(5)?,
            created_at: r.get(6)?,
        })
    })
    .map(|it| it.flatten().collect())
    .unwrap_or_default()
}

pub async fn add_share(State(st): State<AppState>, user: AuthUser, Path(node_id): Path<String>, Json(req): Json<ShareUserReq>) -> ApiResult<Json<Vec<ShareGrant>>> {
    let conn = st.db.lock().map_err(db_err)?;
    let Some(r) = resolve_role(&conn, &user.id, &node_id) else { return Err(err(StatusCode::NOT_FOUND, "Not found")); };
    if !r.can_edit() { return Err(err(StatusCode::FORBIDDEN, "Editor or owner role required to share")); }
    let target_id: String = conn
        .query_row("SELECT id FROM users WHERE lower(email) = lower(?1)", [req.email.trim()], |row| row.get(0))
        .map_err(|_| err(StatusCode::NOT_FOUND, "User email not found. Ask them to sign in once first."))?;
    let role_str = match req.role { Role::Owner => "editor", other => other.as_str() };
    conn.execute(
        "INSERT INTO shares(id, node_id, target_user_id, role, created_by, created_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(node_id, target_user_id) DO UPDATE SET role = ?4",
        params![new_id(), node_id, target_id, role_str, user.id, now_ts()],
    )
    .map_err(db_err)?;
    let name: String = conn.query_row("SELECT name FROM nodes WHERE id = ?1", [&node_id], |row| row.get(0)).unwrap_or_default();
    log_activity(&conn, Some(&node_id), &name, &user.id, "share", req.email.trim());
    let list = list_shares_inner(&conn, &node_id);
    drop(conn);
    st.broadcast("refresh", Some(node_id), None, "Sharing updated");
    Ok(Json(list))
}

pub async fn remove_share(State(st): State<AppState>, user: AuthUser, Path((node_id, target_id)): Path<(String, String)>) -> ApiResult<Json<Vec<ShareGrant>>> {
    let conn = st.db.lock().map_err(db_err)?;
    let Some(r) = resolve_role(&conn, &user.id, &node_id) else { return Err(err(StatusCode::NOT_FOUND, "Not found")); };
    if !r.can_edit() && target_id != user.id { return Err(err(StatusCode::FORBIDDEN, "Not allowed")); }
    conn.execute("DELETE FROM shares WHERE node_id = ?1 AND target_user_id = ?2", params![node_id, target_id]).map_err(db_err)?;
    Ok(Json(list_shares_inner(&conn, &node_id)))
}

pub async fn create_link(State(st): State<AppState>, user: AuthUser, Path(node_id): Path<String>, Json(req): Json<CreateLinkReq>) -> ApiResult<Json<PublicLink>> {
    let pw_hash = match req.password.as_deref().filter(|s| !s.is_empty()) {
        Some(pw) => Some(hash_password(pw).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e))?),
        None => None,
    };
    let tok = new_token().chars().take(24).collect::<String>();
    let now = now_ts();
    let expires_at = req.expires_hours.filter(|h| *h > 0).map(|h| now + (h.min(8760) * 3600) as i64);
    let role_str = match req.role { Role::Owner => "viewer", other => other.as_str() };
    let conn = st.db.lock().map_err(db_err)?;
    let Some(r) = resolve_role(&conn, &user.id, &node_id) else { return Err(err(StatusCode::NOT_FOUND, "Not found")); };
    if !r.can_edit() { return Err(err(StatusCode::FORBIDDEN, "Editor or owner required")); }
    conn.execute(
        "INSERT INTO public_links(token, node_id, role, password_hash, allow_download, expires_at, created_by, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![tok, node_id, role_str, pw_hash, i64::from(req.allow_download), expires_at, user.id, now],
    )
    .map_err(db_err)?;
    Ok(Json(PublicLink {
        token: tok,
        node_id,
        role: Role::parse(role_str),
        has_password: pw_hash.is_some(),
        allow_download: req.allow_download,
        expires_at,
        created_at: now,
    }))
}

pub async fn delete_link(State(st): State<AppState>, user: AuthUser, Path((node_id, token)): Path<(String, String)>) -> ApiResult<Json<serde_json::Value>> {
    let conn = st.db.lock().map_err(db_err)?;
    let Some(r) = resolve_role(&conn, &user.id, &node_id) else { return Err(err(StatusCode::NOT_FOUND, "Not found")); };
    if !r.can_edit() { return Err(err(StatusCode::FORBIDDEN, "Editor or owner required")); }
    conn.execute("DELETE FROM public_links WHERE token = ?1 AND node_id = ?2", params![token, node_id]).map_err(db_err)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

type LinkRow = (String, String, Option<String>, bool, Option<i64>, String, String, i64, bool);

fn load_link_row(conn: &Connection, token: &str) -> Option<LinkRow> {
    conn.query_row(
        "SELECT l.node_id, l.role, l.password_hash, l.allow_download, l.expires_at, n.name, n.mime, n.size, n.is_folder
         FROM public_links l JOIN nodes n ON n.id = l.node_id WHERE l.token = ?1 AND n.trashed_at IS NULL",
        [token],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get::<_, i64>(8)? != 0)),
    )
    .ok()
}

pub async fn public_link_info(State(st): State<AppState>, Path(token): Path<String>) -> ApiResult<Json<PublicLinkInfoResp>> {
    let conn = st.db.lock().map_err(db_err)?;
    let Some((_, role, pw_hash, allow_dl, exp, name, mime, size, is_folder)) = load_link_row(&conn, &token) else {
        return Err(err(StatusCode::NOT_FOUND, "Link not found or removed"));
    };
    let expired = exp.is_some_and(|e| e <= now_ts());
    Ok(Json(PublicLinkInfoResp {
        token,
        kind: classify_kind(&name, &mime, is_folder),
        name,
        mime,
        size: size.max(0) as u64,
        is_folder,
        role: Role::parse(&role),
        allow_download: allow_dl,
        needs_password: pw_hash.is_some(),
        expired,
    }))
}

pub async fn public_link_verify(State(st): State<AppState>, Path(token): Path<String>, Json(req): Json<LinkAccessReq>) -> ApiResult<Json<serde_json::Value>> {
    let conn = st.db.lock().map_err(db_err)?;
    let Some((_, _, pw_hash, _, exp, _, _, _, _)) = load_link_row(&conn, &token) else {
        return Err(err(StatusCode::NOT_FOUND, "Link not found"));
    };
    if exp.is_some_and(|e| e <= now_ts()) {
        return Err(err(StatusCode::GONE, "Link has expired"));
    }
    if let Some(h) = pw_hash
        && !verify_password(&req.password, &h) {
            return Err(err(StatusCode::UNAUTHORIZED, "Incorrect password"));
        }
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn public_link_download(State(st): State<AppState>, Path(token): Path<String>, Query(q): Query<PublicDownloadQuery>, headers: HeaderMap) -> ApiResult<Response> {
    let (node_id, name, mime, size, is_folder, sha) = {
        let conn = st.db.lock().map_err(db_err)?;
        let Some((nid, _, pw_hash, allow_dl, exp, name, mime, size, is_folder)) = load_link_row(&conn, &token) else {
            return Err(err(StatusCode::NOT_FOUND, "Link not found"));
        };
        if exp.is_some_and(|e| e <= now_ts()) { return Err(err(StatusCode::GONE, "Link has expired")); }
        if q.inline != Some(1) && !allow_dl { return Err(err(StatusCode::FORBIDDEN, "Download disabled for this link")); }
        if let Some(h) = pw_hash {
            let supplied = q.password.as_deref().unwrap_or("");
            if !verify_password(supplied, &h) { return Err(err(StatusCode::UNAUTHORIZED, "Password required")); }
        }
        if is_folder {
            let z = zip_folder_bytes(&conn, &st.cfg.data_dir, &nid).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            let safe = name.replace(['"', '\r', '\n', '\\'], "_");
            return Response::builder()
                .status(StatusCode::OK)
                .header(CONTENT_TYPE, "application/zip")
                .header(CONTENT_DISPOSITION, format!("attachment; filename=\"{safe}.zip\""))
                .header(CONTENT_LENGTH, z.len().to_string())
                .body(Body::from(z))
                .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()));
        }
        let sha: Option<String> = conn.query_row("SELECT sha256 FROM nodes WHERE id = ?1", [&nid], |r| r.get(0)).ok().flatten();
        (nid, name, mime, size.max(0) as u64, is_folder, sha)
    };
    let _ = (node_id, is_folder);
    let Some(h) = sha else { return Err(err(StatusCode::NOT_FOUND, "File empty")); };
    serve_blob_response(&st.cfg.data_dir, &name, &mime, &h, size, q.inline == Some(1), &headers)
}

fn load_drive_members(conn: &Connection, drive_id: &str) -> Vec<SharedDriveMember> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT m.user_id, u.email, u.name, m.role FROM shared_drive_members m JOIN users u ON u.id = m.user_id WHERE m.drive_id = ?1",
    ) else {
        return vec![];
    };
    stmt.query_map([drive_id], |r| {
        Ok(SharedDriveMember { user_id: r.get(0)?, email: r.get(1)?, name: r.get(2)?, role: Role::parse(&r.get::<_, String>(3)?) })
    })
    .map(|it| it.flatten().collect())
    .unwrap_or_default()
}

pub async fn list_drives(State(st): State<AppState>, user: AuthUser) -> ApiResult<Json<Vec<SharedDrive>>> {
    let conn = st.db.lock().map_err(db_err)?;
    let mut stmt = conn.prepare(
        "SELECT d.id, d.name, d.color, d.created_by, d.created_at, m.role
         FROM shared_drives d JOIN shared_drive_members m ON m.drive_id = d.id WHERE m.user_id = ?1 ORDER BY d.name",
    ).map_err(db_err)?;
    let rows: Vec<(String, String, String, String, i64, String)> = stmt
        .query_map([&user.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
        .map_err(db_err)?.flatten().collect();
    drop(stmt);
    let out = rows.into_iter().map(|(id, name, color, created_by, created_at, role)| {
        let members = load_drive_members(&conn, &id);
        SharedDrive { id, name, color, created_by, created_at, my_role: Role::parse(&role), members }
    }).collect();
    Ok(Json(out))
}

pub async fn create_drive(State(st): State<AppState>, user: AuthUser, Json(req): Json<CreateSharedDriveReq>) -> ApiResult<Json<SharedDrive>> {
    let name = req.name.trim();
    if name.is_empty() { return Err(err(StatusCode::BAD_REQUEST, "Drive name required")); }
    let id = new_id();
    let now = now_ts();
    let color = req.color.unwrap_or_else(|| "#0B57D0".into());
    let conn = st.db.lock().map_err(db_err)?;
    conn.execute("INSERT INTO shared_drives(id, name, color, created_by, created_at) VALUES(?1, ?2, ?3, ?4, ?5)", params![id, name, color, user.id, now]).map_err(db_err)?;
    conn.execute("INSERT INTO shared_drive_members(drive_id, user_id, role) VALUES(?1, ?2, 'owner')", params![id, user.id]).map_err(db_err)?;
    let members = load_drive_members(&conn, &id);
    Ok(Json(SharedDrive { id, name: name.into(), color, created_by: user.id, created_at: now, my_role: Role::Owner, members }))
}

pub async fn add_drive_member(State(st): State<AppState>, user: AuthUser, Path(drive_id): Path<String>, Json(req): Json<AddDriveMemberReq>) -> ApiResult<Json<Vec<SharedDriveMember>>> {
    let conn = st.db.lock().map_err(db_err)?;
    if drive_role(&conn, &user.id, &drive_id) != Some(Role::Owner) {
        return Err(err(StatusCode::FORBIDDEN, "Only drive owner can manage members"));
    }
    let tid: String = conn.query_row("SELECT id FROM users WHERE lower(email) = lower(?1)", [req.email.trim()], |r| r.get(0))
        .map_err(|_| err(StatusCode::NOT_FOUND, "User not found"))?;
    conn.execute(
        "INSERT INTO shared_drive_members(drive_id, user_id, role) VALUES(?1, ?2, ?3)
         ON CONFLICT(drive_id, user_id) DO UPDATE SET role = ?3",
        params![drive_id, tid, req.role.as_str()],
    ).map_err(db_err)?;
    Ok(Json(load_drive_members(&conn, &drive_id)))
}
