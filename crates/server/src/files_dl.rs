//! Trash, restore, permanent purge, HTTP Range streaming, and live folder ZIP downloads.
use crate::auth::AuthUser;
use crate::blobs;
use crate::db;
use crate::perm::{log_activity, resolve_role};
use crate::state::{db_err, err, now_ts, ApiResult, AppState};
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::header::{
    ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE,
};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::Json;
use rusqlite::{params, Connection};
use serde::Deserialize;
use std::io::{Cursor, Write};

#[derive(Deserialize)]
pub struct DownloadQuery {
    pub inline: Option<u8>,
}

pub async fn trash_node(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>) -> ApiResult<Json<serde_json::Value>> {
    let conn = st.db.lock().map_err(db_err)?;
    let Some(r) = resolve_role(&conn, &user.id, &id) else { return Err(err(StatusCode::NOT_FOUND, "Not found")); };
    if !r.can_edit() { return Err(err(StatusCode::FORBIDDEN, "Read-only")); }
    let name: String = conn.query_row("SELECT name FROM nodes WHERE id = ?1", [&id], |row| row.get(0)).unwrap_or_default();
    conn.execute("UPDATE nodes SET trashed_at = ?1 WHERE id = ?2", params![now_ts(), id]).map_err(db_err)?;
    log_activity(&conn, Some(&id), &name, &user.id, "trash", "");
    drop(conn);
    st.broadcast("refresh", Some(id), None, "Moved to trash");
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn restore_node(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>) -> ApiResult<Json<serde_json::Value>> {
    let conn = st.db.lock().map_err(db_err)?;
    let Some(r) = resolve_role(&conn, &user.id, &id) else { return Err(err(StatusCode::NOT_FOUND, "Not found")); };
    if !r.can_edit() { return Err(err(StatusCode::FORBIDDEN, "Read-only")); }
    conn.execute("UPDATE nodes SET trashed_at = NULL WHERE id = ?1", [&id]).map_err(db_err)?;
    drop(conn);
    st.broadcast("refresh", Some(id), None, "Restored from trash");
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn delete_node(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>) -> ApiResult<Json<serde_json::Value>> {
    let conn = st.db.lock().map_err(db_err)?;
    let Some(r) = resolve_role(&conn, &user.id, &id) else { return Err(err(StatusCode::NOT_FOUND, "Not found")); };
    if !r.is_owner() && !user.is_admin { return Err(err(StatusCode::FORBIDDEN, "Only owner can permanently delete")); }
    let sha: Option<String> = conn.query_row("SELECT sha256 FROM nodes WHERE id = ?1", [&id], |row| row.get(0)).ok().flatten();
    db::remove_fts(&conn, &id);
    conn.execute("DELETE FROM nodes WHERE id = ?1", [&id]).map_err(db_err)?;
    if let Some(h) = sha {
        blobs::gc_if_unreferenced(&conn, &st.cfg.data_dir, &h);
    }
    drop(conn);
    st.broadcast("refresh", Some(id), None, "Deleted permanently");
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn empty_trash(State(st): State<AppState>, user: AuthUser) -> ApiResult<Json<serde_json::Value>> {
    let conn = st.db.lock().map_err(db_err)?;
    let mut stmt = conn.prepare("SELECT id, sha256 FROM nodes WHERE owner_id = ?1 AND trashed_at IS NOT NULL").map_err(db_err)?;
    let rows: Vec<(String, Option<String>)> = stmt.query_map([&user.id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(db_err)?.flatten().collect();
    drop(stmt);
    for (id, _) in &rows {
        db::remove_fts(&conn, id);
    }
    conn.execute("DELETE FROM nodes WHERE owner_id = ?1 AND trashed_at IS NOT NULL", [&user.id]).map_err(db_err)?;
    for (_, sha) in rows {
        if let Some(h) = sha {
            blobs::gc_if_unreferenced(&conn, &st.cfg.data_dir, &h);
        }
    }
    drop(conn);
    st.broadcast("refresh", None, None, "Trash emptied");
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub fn serve_blob_response(
    data_dir: &std::path::Path,
    name: &str,
    mime: &str,
    sha256: &str,
    size: u64,
    inline: bool,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    let disp_kind = if inline { "inline" } else { "attachment" };
    let safe_name = name.replace(['"', '\r', '\n', '\\'], "_");
    let disp = format!("{disp_kind}; filename=\"{safe_name}\"");

    if let Some(range_hdr) = headers.get(RANGE).and_then(|v| v.to_str().ok())
        && let Some(spec) = range_hdr.strip_prefix("bytes=")
            && let Some((a, b)) = spec.split_once('-') {
                let start: u64 = a.trim().parse().unwrap_or(0).min(size.saturating_sub(1));
                let end: u64 = b.trim().parse().ok().unwrap_or(size.saturating_sub(1)).min(size.saturating_sub(1));
                if start <= end && size > 0 {
                    let data = blobs::read_range(data_dir, sha256, start, end)
                        .map_err(|_| err(StatusCode::NOT_FOUND, "Blob missing"))?;
                    let len = data.len();
                    return Response::builder()
                        .status(StatusCode::PARTIAL_CONTENT)
                        .header(CONTENT_TYPE, mime)
                        .header(CONTENT_DISPOSITION, disp)
                        .header(ACCEPT_RANGES, "bytes")
                        .header(CONTENT_RANGE, format!("bytes {start}-{end}/{size}"))
                        .header(CONTENT_LENGTH, len.to_string())
                        .body(Body::from(data))
                        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()));
                }
            }

    let data = blobs::read_all(data_dir, sha256).map_err(|_| err(StatusCode::NOT_FOUND, "Blob missing"))?;
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, mime)
        .header(CONTENT_DISPOSITION, disp)
        .header(ACCEPT_RANGES, "bytes")
        .header(CONTENT_LENGTH, data.len().to_string())
        .body(Body::from(data))
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

pub fn zip_folder_bytes(conn: &Connection, data_dir: &std::path::Path, folder_id: &str) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    {
        let mut zw = zip::ZipWriter::new(Cursor::new(&mut buf));
        let opt = zip::write::SimpleFileOptions::default();
        collect_zip(conn, data_dir, folder_id, "", &mut zw, opt)?;
        zw.finish().map_err(|e| e.to_string())?;
    }
    Ok(buf)
}

fn collect_zip(
    conn: &Connection,
    data_dir: &std::path::Path,
    parent_id: &str,
    prefix: &str,
    zw: &mut zip::ZipWriter<Cursor<&mut Vec<u8>>>,
    opt: zip::write::SimpleFileOptions,
) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT id, name, is_folder, sha256 FROM nodes WHERE parent_id = ?1 AND trashed_at IS NULL")
        .map_err(|e| e.to_string())?;
    let rows: Vec<(String, String, bool, Option<String>)> = stmt
        .query_map([parent_id], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0, r.get(3)?)))
        .map_err(|e| e.to_string())?
        .flatten()
        .collect();
    drop(stmt);
    for (id, name, is_folder, sha) in rows {
        let safe = name.replace(['/', '\\'], "_");
        let path = if prefix.is_empty() { safe } else { format!("{prefix}/{safe}") };
        if is_folder {
            collect_zip(conn, data_dir, &id, &path, zw, opt)?;
        } else if let Some(h) = sha
            && let Ok(bytes) = blobs::read_all(data_dir, &h) {
                zw.start_file(&path, opt).map_err(|e| e.to_string())?;
                zw.write_all(&bytes).map_err(|e| e.to_string())?;
            }
    }
    Ok(())
}

pub async fn download_node(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<DownloadQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let (name, mime, is_folder, sha, size) = {
        let conn = st.db.lock().map_err(db_err)?;
        if resolve_role(&conn, &user.id, &id).is_none() {
            return Err(err(StatusCode::NOT_FOUND, "Not found"));
        }
        let row: (String, String, i64, Option<String>, i64) = conn
            .query_row("SELECT name, mime, is_folder, sha256, size FROM nodes WHERE id = ?1", [&id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .map_err(|_| err(StatusCode::NOT_FOUND, "Not found"))?;
        if row.2 != 0 {
            let zip_bytes = zip_folder_bytes(&conn, &st.cfg.data_dir, &id)
                .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            let safe = row.0.replace(['"', '\r', '\n', '\\'], "_");
            return Response::builder()
                .status(StatusCode::OK)
                .header(CONTENT_TYPE, "application/zip")
                .header(CONTENT_DISPOSITION, format!("attachment; filename=\"{safe}.zip\""))
                .header(CONTENT_LENGTH, zip_bytes.len().to_string())
                .body(Body::from(zip_bytes))
                .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()));
        }
        (row.0, row.1, false, row.3, row.4.max(0) as u64)
    };
    let _ = is_folder;
    let Some(hash) = sha else {
        return Err(err(StatusCode::NOT_FOUND, "Empty file"));
    };
    serve_blob_response(&st.cfg.data_dir, &name, &mime, &hash, size, q.inline == Some(1), &headers)
}
