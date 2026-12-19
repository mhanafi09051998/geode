//! Full-text search (SQLite FTS5 + LIKE fallback), comments, activity feed, and admin quota controls.
use crate::auth::AuthUser;
use crate::files::load_node;
use crate::perm::{log_activity, resolve_role, user_storage_used};
use crate::state::{db_err, err, new_id, now_ts, ApiResult, AppState};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use geode_shared::{ActivityItem, CommentItem, CommentReq, FileNode, UpdateQuotaReq, UserInfo};
use rusqlite::params;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct SearchQuery {
    pub q: String,
    pub kind: Option<String>,
}

pub async fn search_nodes(State(st): State<AppState>, user: AuthUser, Query(q): Query<SearchQuery>) -> ApiResult<Json<Vec<FileNode>>> {
    let term = q.q.trim();
    if term.is_empty() {
        return Ok(Json(vec![]));
    }
    let conn = st.db.lock().map_err(db_err)?;
    let mut ids: Vec<String> = Vec::new();
    let fts_query = term
        .split_whitespace()
        .map(|w| format!("\"{}\"*", w.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" ");
    if let Ok(mut stmt) = conn.prepare(
        "SELECT f.node_id FROM nodes_fts f JOIN nodes n ON n.id = f.node_id
         WHERE nodes_fts MATCH ?1 AND n.trashed_at IS NULL LIMIT 100",
    )
        && let Ok(rows) = stmt.query_map([&fts_query], |r| r.get::<_, String>(0)) {
            ids.extend(rows.flatten());
        }
    if ids.is_empty() {
        let like = format!("%{}%", term.to_ascii_lowercase());
        if let Ok(mut stmt) = conn.prepare(
            "SELECT id FROM nodes WHERE (lower(name) LIKE ?1 OR lower(text_content) LIKE ?1) AND trashed_at IS NULL LIMIT 100",
        )
            && let Ok(rows) = stmt.query_map([&like], |r| r.get::<_, String>(0)) {
                ids.extend(rows.flatten());
            }
    }
    let mut out = Vec::new();
    for id in ids {
        if let Some(n) = load_node(&conn, &user.id, &id) {
            if let Some(kf) = q.kind.as_deref().filter(|k| !k.is_empty() && *k != "all")
                && !format!("{:?}", n.kind).eq_ignore_ascii_case(kf) {
                    continue;
                }
            out.push(n);
        }
    }
    Ok(Json(out))
}

pub async fn list_comments(State(st): State<AppState>, user: AuthUser, Path(node_id): Path<String>) -> ApiResult<Json<Vec<CommentItem>>> {
    let conn = st.db.lock().map_err(db_err)?;
    if resolve_role(&conn, &user.id, &node_id).is_none() {
        return Err(err(StatusCode::NOT_FOUND, "Not found"));
    }
    let mut stmt = conn.prepare(
        "SELECT c.id, c.node_id, c.author_id, u.name, c.body, c.resolved, c.created_at
         FROM comments c JOIN users u ON u.id = c.author_id WHERE c.node_id = ?1 ORDER BY c.created_at ASC",
    ).map_err(db_err)?;
    let rows = stmt.query_map([&node_id], |r| {
        Ok(CommentItem {
            id: r.get(0)?,
            node_id: r.get(1)?,
            author_id: r.get(2)?,
            author_name: r.get(3)?,
            body: r.get(4)?,
            resolved: r.get::<_, i64>(5)? != 0,
            created_at: r.get(6)?,
        })
    }).map_err(db_err)?;
    Ok(Json(rows.flatten().collect()))
}

pub async fn add_comment(State(st): State<AppState>, user: AuthUser, Path(node_id): Path<String>, Json(req): Json<CommentReq>) -> ApiResult<Json<CommentItem>> {
    let body = req.body.trim();
    if body.is_empty() { return Err(err(StatusCode::BAD_REQUEST, "Comment cannot be empty")); }
    let id = new_id();
    let now = now_ts();
    let conn = st.db.lock().map_err(db_err)?;
    let Some(r) = resolve_role(&conn, &user.id, &node_id) else { return Err(err(StatusCode::NOT_FOUND, "Not found")); };
    if !r.can_comment() { return Err(err(StatusCode::FORBIDDEN, "Comment permission required")); }
    conn.execute(
        "INSERT INTO comments(id, node_id, author_id, body, resolved, created_at) VALUES(?1, ?2, ?3, ?4, 0, ?5)",
        params![id, node_id, user.id, body, now],
    ).map_err(db_err)?;
    let name: String = conn.query_row("SELECT name FROM nodes WHERE id = ?1", [&node_id], |row| row.get(0)).unwrap_or_default();
    log_activity(&conn, Some(&node_id), &name, &user.id, "comment", body);
    drop(conn);
    let item = CommentItem { id, node_id: node_id.clone(), author_id: user.id, author_name: user.name, body: body.into(), resolved: false, created_at: now };
    st.collab.broadcast_doc(&node_id, geode_shared::CollabMsg::CommentAdded { comment: item.clone() });
    st.broadcast("refresh", Some(node_id), None, "Comment added");
    Ok(Json(item))
}

pub async fn resolve_comment(State(st): State<AppState>, user: AuthUser, Path((node_id, comment_id)): Path<(String, String)>) -> ApiResult<Json<serde_json::Value>> {
    let conn = st.db.lock().map_err(db_err)?;
    let Some(r) = resolve_role(&conn, &user.id, &node_id) else { return Err(err(StatusCode::NOT_FOUND, "Not found")); };
    if !r.can_comment() { return Err(err(StatusCode::FORBIDDEN, "Forbidden")); }
    conn.execute("UPDATE comments SET resolved = 1 - resolved WHERE id = ?1 AND node_id = ?2", params![comment_id, node_id]).map_err(db_err)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn list_activity(State(st): State<AppState>, user: AuthUser, Path(node_id): Path<String>) -> ApiResult<Json<Vec<ActivityItem>>> {
    let conn = st.db.lock().map_err(db_err)?;
    if resolve_role(&conn, &user.id, &node_id).is_none() {
        return Err(err(StatusCode::NOT_FOUND, "Not found"));
    }
    let mut stmt = conn.prepare(
        "SELECT a.id, a.node_id, a.node_name, u.name, a.action, a.detail, a.created_at
         FROM activities a JOIN users u ON u.id = a.actor_id WHERE a.node_id = ?1 ORDER BY a.created_at DESC LIMIT 60",
    ).map_err(db_err)?;
    let rows = stmt.query_map([&node_id], |r| {
        Ok(ActivityItem { id: r.get(0)?, node_id: r.get(1)?, node_name: r.get(2)?, actor_name: r.get(3)?, action: r.get(4)?, detail: r.get(5)?, created_at: r.get(6)? })
    }).map_err(db_err)?;
    Ok(Json(rows.flatten().collect()))
}

pub async fn admin_list_users(State(st): State<AppState>, user: AuthUser) -> ApiResult<Json<Vec<UserInfo>>> {
    if !user.is_admin { return Err(err(StatusCode::FORBIDDEN, "Admin only")); }
    let conn = st.db.lock().map_err(db_err)?;
    let mut stmt = conn.prepare("SELECT id, email, name, is_admin, quota_bytes, created_at FROM users ORDER BY created_at ASC").map_err(db_err)?;
    let raw: Vec<(String, String, String, bool, u64, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0, r.get::<_, i64>(4)?.max(0) as u64, r.get(5)?)))
        .map_err(db_err)?.flatten().collect();
    drop(stmt);
    let out = raw.into_iter().map(|(id, email, name, is_admin, quota_bytes, created_at)| {
        let used_bytes = user_storage_used(&conn, &id);
        UserInfo { id, email, name, is_admin, quota_bytes, used_bytes, created_at }
    }).collect();
    Ok(Json(out))
}

pub async fn admin_update_user(State(st): State<AppState>, user: AuthUser, Path(target_id): Path<String>, Json(req): Json<UpdateQuotaReq>) -> ApiResult<Json<serde_json::Value>> {
    if !user.is_admin { return Err(err(StatusCode::FORBIDDEN, "Admin only")); }
    let conn = st.db.lock().map_err(db_err)?;
    if let Some(adm) = req.is_admin {
        conn.execute("UPDATE users SET quota_bytes = ?1, is_admin = ?2 WHERE id = ?3", params![req.quota_bytes as i64, i64::from(adm), target_id]).map_err(db_err)?;
    } else {
        conn.execute("UPDATE users SET quota_bytes = ?1 WHERE id = ?2", params![req.quota_bytes as i64, target_id]).map_err(db_err)?;
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}
