//! Direct multipart upload and resumable chunked uploads with deduplication and versioning.
use crate::auth::AuthUser;
use crate::blobs;
use crate::db;
use crate::files::load_node;
use crate::perm::{drive_role, log_activity, resolve_role, user_storage_used};
use crate::state::{db_err, err, new_id, now_ts, ApiResult, AppState};
use axum::body::Bytes;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use geode_shared::{guess_mime, FileNode, UploadInitReq, UploadInitResp};
use rusqlite::params;
use serde::Deserialize;

const CHUNK_SIZE: u64 = 4 * 1024 * 1024;

#[derive(Deserialize)]
pub struct ChunkQuery {
    pub index: u64,
}

#[derive(Deserialize)]
pub struct DirectUploadQuery {
    pub parent_id: Option<String>,
    pub drive_id: Option<String>,
}

fn extract_indexable_text(name: &str, mime: &str, bytes: &[u8]) -> String {
    let lower = name.to_ascii_lowercase();
    let is_text = mime.starts_with("text/")
        || mime == "application/json"
        || lower.ends_with(".md")
        || lower.ends_with(".txt")
        || lower.ends_with(".rs")
        || lower.ends_with(".csv")
        || lower.ends_with(".gdoc")
        || lower.ends_with(".gsheet")
        || lower.ends_with(".gslides");
    if is_text && bytes.len() <= 512 * 1024 {
        String::from_utf8_lossy(bytes).chars().take(16_000).collect()
    } else {
        String::new()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn upsert_file_node(
    conn: &rusqlite::Connection,
    user: &AuthUser,
    parent_id: Option<&str>,
    drive_id: Option<&str>,
    filename: &str,
    mime: &str,
    sha256: &str,
    size: u64,
    text_content: &str,
) -> Result<FileNode, axum::response::Response> {
    if drive_id.is_none() {
        let used = user_storage_used(conn, &user.id);
        if used.saturating_add(size) > user.quota_bytes {
            return Err(err(StatusCode::INSUFFICIENT_STORAGE, "Storage quota exceeded"));
        }
    }
    let clean_name = filename.trim().replace(['/', '\\'], "_");
    let now = now_ts();
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM nodes WHERE name = ?1 AND is_folder = 0 AND trashed_at IS NULL
             AND ((?2 IS NULL AND parent_id IS NULL) OR parent_id = ?2)
             AND ((?3 IS NULL AND drive_id IS NULL AND owner_id = ?4) OR drive_id = ?3)",
            params![clean_name, parent_id, drive_id, user.id],
            |r| r.get(0),
        )
        .ok();

    let node_id = if let Some(eid) = existing {
        let vnum: u32 = conn
            .query_row("SELECT COALESCE(MAX(version_num), 0) + 1 FROM versions WHERE node_id = ?1", [&eid], |r| r.get(0))
            .unwrap_or(1);
        conn.execute(
            "UPDATE nodes SET sha256 = ?1, size = ?2, mime = ?3, updated_at = ?4, text_content = ?5 WHERE id = ?6",
            params![sha256, size as i64, mime, now, text_content, eid],
        ).map_err(db_err)?;
        conn.execute(
            "INSERT INTO versions(id, node_id, version_num, sha256, size, author_id, created_at, note)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, 'Updated file')",
            params![new_id(), eid, vnum, sha256, size as i64, user.id, now],
        ).map_err(db_err)?;
        log_activity(conn, Some(&eid), &clean_name, &user.id, "upload_version", &format!("v{vnum}"));
        eid
    } else {
        let nid = new_id();
        conn.execute(
            "INSERT INTO nodes(id, owner_id, drive_id, parent_id, name, is_folder, mime, size, sha256, created_at, updated_at, text_content)
             VALUES(?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?8, ?9, ?9, ?10)",
            params![nid, user.id, drive_id, parent_id, clean_name, mime, size as i64, sha256, now, text_content],
        ).map_err(db_err)?;
        conn.execute(
            "INSERT INTO versions(id, node_id, version_num, sha256, size, author_id, created_at, note)
             VALUES(?1, ?2, 1, ?3, ?4, ?5, ?6, 'Initial upload')",
            params![new_id(), nid, sha256, size as i64, user.id, now],
        ).map_err(db_err)?;
        log_activity(conn, Some(&nid), &clean_name, &user.id, "upload", "");
        nid
    };
    db::reindex_fts(conn, &node_id, &clean_name, text_content);
    load_node(conn, &user.id, &node_id).ok_or_else(|| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed loading node"))
}

pub async fn direct_upload(
    State(st): State<AppState>,
    user: AuthUser,
    Query(q): Query<DirectUploadQuery>,
    mut mp: Multipart,
) -> ApiResult<Json<Vec<FileNode>>> {
    let mut created = Vec::new();
    while let Ok(Some(field)) = mp.next_field().await {
        let fname = field.file_name().unwrap_or("upload.bin").to_string();
        let mime = field
            .content_type()
            .filter(|m| !m.is_empty() && *m != "application/octet-stream")
            .map(str::to_string)
            .unwrap_or_else(|| guess_mime(&fname).to_string());
        let data = field.bytes().await.map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
        let (sha, size) = blobs::store_bytes(&st.cfg.data_dir, &data).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let txt = extract_indexable_text(&fname, &mime, &data);
        let node = {
            let conn = st.db.lock().map_err(db_err)?;
            if let Some(pid) = q.parent_id.as_deref() {
                if !resolve_role(&conn, &user.id, pid).is_some_and(|r| r.can_edit()) {
                    return Err(err(StatusCode::FORBIDDEN, "Target folder read-only"));
                }
            } else if let Some(did) = q.drive_id.as_deref()
                && !drive_role(&conn, &user.id, did).is_some_and(|r| r.can_edit()) {
                    return Err(err(StatusCode::FORBIDDEN, "Drive read-only"));
                }
            upsert_file_node(&conn, &user, q.parent_id.as_deref(), q.drive_id.as_deref(), &fname, &mime, &sha, size, &txt)?
        };
        st.broadcast("refresh", Some(node.id.clone()), node.parent_id.clone(), "File uploaded");
        created.push(node);
    }
    Ok(Json(created))
}

pub async fn init_upload(State(st): State<AppState>, user: AuthUser, Json(req): Json<UploadInitReq>) -> ApiResult<Json<UploadInitResp>> {
    let conn = st.db.lock().map_err(db_err)?;
    if req.drive_id.is_none() && user_storage_used(&conn, &user.id).saturating_add(req.total_size) > user.quota_bytes {
        return Err(err(StatusCode::INSUFFICIENT_STORAGE, "Storage quota exceeded"));
    }
    if let Some(pid) = req.parent_id.as_deref()
        && !resolve_role(&conn, &user.id, pid).is_some_and(|r| r.can_edit()) {
            return Err(err(StatusCode::FORBIDDEN, "Target folder read-only"));
        }
    let uid = new_id();
    let mime = req.mime.unwrap_or_else(|| guess_mime(&req.filename).to_string());
    conn.execute(
        "INSERT INTO uploads(id, user_id, parent_id, drive_id, filename, mime, total_size, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![uid, user.id, req.parent_id, req.drive_id, req.filename, mime, req.total_size as i64, now_ts()],
    ).map_err(db_err)?;
    Ok(Json(UploadInitResp { upload_id: uid, chunk_size: CHUNK_SIZE }))
}

pub async fn upload_chunk(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<ChunkQuery>,
    body: Bytes,
) -> ApiResult<Json<serde_json::Value>> {
    {
        let conn = st.db.lock().map_err(db_err)?;
        let owner: String = conn.query_row("SELECT user_id FROM uploads WHERE id = ?1", [&id], |r| r.get(0))
            .map_err(|_| err(StatusCode::NOT_FOUND, "Upload session not found"))?;
        if owner != user.id { return Err(err(StatusCode::FORBIDDEN, "Forbidden")); }
    }
    blobs::write_chunk(&st.cfg.data_dir, &id, q.index, &body)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true, "index": q.index, "bytes": body.len() })))
}

pub async fn complete_upload(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>) -> ApiResult<Json<FileNode>> {
    let (parent_id, drive_id, filename, mime) = {
        let conn = st.db.lock().map_err(db_err)?;
        let row: (String, Option<String>, Option<String>, String, String) = conn.query_row(
            "SELECT user_id, parent_id, drive_id, filename, mime FROM uploads WHERE id = ?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        ).map_err(|_| err(StatusCode::NOT_FOUND, "Upload session not found"))?;
        if row.0 != user.id { return Err(err(StatusCode::FORBIDDEN, "Forbidden")); }
        (row.1, row.2, row.3, row.4)
    };
    let (sha, size) = blobs::assemble_chunks(&st.cfg.data_dir, &id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let txt = if size <= 512 * 1024 {
        blobs::read_all(&st.cfg.data_dir, &sha)
            .map(|b| extract_indexable_text(&filename, &mime, &b))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let node = {
        let conn = st.db.lock().map_err(db_err)?;
        let _ = conn.execute("DELETE FROM uploads WHERE id = ?1", [&id]);
        upsert_file_node(&conn, &user, parent_id.as_deref(), drive_id.as_deref(), &filename, &mime, &sha, size, &txt)?
    };
    st.broadcast("refresh", Some(node.id.clone()), node.parent_id.clone(), "Upload completed");
    Ok(Json(node))
}
