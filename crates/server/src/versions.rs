use crate::auth::AuthUser;
use crate::blobs;
use crate::files_dl::serve_blob_response;
use crate::perm::{log_activity, resolve_role};
use crate::state::{db_err, err, new_id, now_ts, ApiResult, AppState};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::Json;
use geode_shared::FileVersion;
use rusqlite::params;

pub async fn list_versions(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>) -> ApiResult<Json<Vec<FileVersion>>> {
    let conn = st.db.lock().map_err(db_err)?;
    if resolve_role(&conn, &user.id, &id).is_none() {
        return Err(err(StatusCode::NOT_FOUND, "Not found"));
    }
    let mut stmt = conn.prepare(
        "SELECT v.id, v.node_id, v.version_num, v.sha256, v.size, u.name, v.created_at, v.note
         FROM versions v JOIN users u ON u.id = v.author_id
         WHERE v.node_id = ?1 ORDER BY v.version_num DESC",
    ).map_err(db_err)?;
    let out = stmt.query_map([&id], |r| {
        Ok(FileVersion {
            id: r.get(0)?,
            node_id: r.get(1)?,
            version_num: r.get(2)?,
            sha256: r.get(3)?,
            size: r.get::<_, i64>(4)?.max(0) as u64,
            author_name: r.get(5)?,
            created_at: r.get(6)?,
            note: r.get(7)?,
        })
    }).map_err(db_err)?.flatten().collect();
    Ok(Json(out))
}

pub async fn download_version(
    State(st): State<AppState>,
    user: AuthUser,
    Path((id, vid)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let (name, mime, sha, size) = {
        let conn = st.db.lock().map_err(db_err)?;
        if resolve_role(&conn, &user.id, &id).is_none() {
            return Err(err(StatusCode::NOT_FOUND, "Not found"));
        }
        let (name, mime): (String, String) = conn.query_row("SELECT name, mime FROM nodes WHERE id = ?1", [&id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|_| err(StatusCode::NOT_FOUND, "Not found"))?;
        let (sha, size): (String, i64) = conn.query_row("SELECT sha256, size FROM versions WHERE id = ?1 AND node_id = ?2", params![vid, id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|_| err(StatusCode::NOT_FOUND, "Version not found"))?;
        (name, mime, sha, size.max(0) as u64)
    };
    serve_blob_response(&st.cfg.data_dir, &name, &mime, &sha, size, false, &headers)
}

pub async fn restore_version(State(st): State<AppState>, user: AuthUser, Path((id, vid)): Path<(String, String)>) -> ApiResult<Json<serde_json::Value>> {
    let conn = st.db.lock().map_err(db_err)?;
    let Some(r) = resolve_role(&conn, &user.id, &id) else {
        return Err(err(StatusCode::NOT_FOUND, "Not found"));
    };
    if !r.can_edit() {
        return Err(err(StatusCode::FORBIDDEN, "Read-only"));
    }
    let (sha, size, vnum_old): (String, i64, u32) = conn
        .query_row("SELECT sha256, size, version_num FROM versions WHERE id = ?1 AND node_id = ?2", params![vid, id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|_| err(StatusCode::NOT_FOUND, "Version not found"))?;
    let name: String = conn.query_row("SELECT name FROM nodes WHERE id = ?1", [&id], |r| r.get(0)).map_err(db_err)?;
    let next_v: u32 = conn.query_row("SELECT COALESCE(MAX(version_num), 0) + 1 FROM versions WHERE node_id = ?1", [&id], |r| r.get(0)).unwrap_or(1);
    let now = now_ts();
    let txt = if size <= 512 * 1024 {
        blobs::read_all(&st.cfg.data_dir, &sha).map(|b| String::from_utf8_lossy(&b).chars().take(16_000).collect::<String>()).unwrap_or_default()
    } else {
        String::new()
    };
    conn.execute("UPDATE nodes SET sha256 = ?1, size = ?2, updated_at = ?3, text_content = ?4 WHERE id = ?5", params![sha, size, now, txt, id]).map_err(db_err)?;
    conn.execute(
        "INSERT INTO versions(id, node_id, version_num, sha256, size, author_id, created_at, note) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![new_id(), id, next_v, sha, size, user.id, now, format!("Restored from v{vnum_old}")],
    ).map_err(db_err)?;
    crate::db::reindex_fts(&conn, &id, &name, &txt);
    log_activity(&conn, Some(&id), &name, &user.id, "restore_version", &format!("v{vnum_old} -> v{next_v}"));
    drop(conn);
    st.broadcast("refresh", Some(id), None, "Version restored");
    Ok(Json(serde_json::json!({ "ok": true, "version_num": next_v })))
}
