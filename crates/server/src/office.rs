//! Native Geode Docs (.docx/.gdoc), Sheets (.xlsx/.gsheet), and Slides (.pptx/.gslides) endpoints.
use crate::auth::AuthUser;
use crate::blobs;
use crate::db;
use crate::files::load_node;
use crate::office_templates;
use crate::perm::{log_activity, resolve_role};
use crate::state::{db_err, err, new_id, now_ts, ApiResult, AppState};
use crate::upload::upsert_file_node;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use geode_shared::{
    guess_mime, CollabMsg, CreateOfficeReq, DocPayload, FileNode, OfficeDocResp, SaveOfficeReq,
    SheetPayload, SlidePage, SlidesPayload,
};
use rusqlite::params;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct ExportNameQuery {
    pub name: String,
}

fn ensure_ext(base: &str, ext: &str) -> String {
    if base.to_ascii_lowercase().ends_with(ext) {
        base.to_string()
    } else {
        format!("{base}{ext}")
    }
}

pub async fn create_office(
    State(st): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateOfficeReq>,
) -> ApiResult<Json<OfficeDocResp>> {
    let base = req.name.trim();
    if base.is_empty() {
        return Err(err(StatusCode::BAD_REQUEST, "Name is required"));
    }
    let kind_lc = req.kind.to_ascii_lowercase();
    let (filename, mime, raw_bytes, content_json, text_index) = match kind_lc.as_str() {
        "gdoc" => {
            let p = DocPayload { title: base.into(), body: format!("# {base}\n\nStart writing here.") };
            let j = serde_json::to_string_pretty(&p).unwrap_or_default();
            (ensure_ext(base, ".gdoc"), "application/vnd.geode.doc", j.as_bytes().to_vec(), j.clone(), j)
        }
        "gsheet" => {
            let p = SheetPayload { title: base.into(), rows: (0..12).map(|_| vec![String::new(); 6]).collect() };
            let j = serde_json::to_string_pretty(&p).unwrap_or_default();
            (ensure_ext(base, ".gsheet"), "application/vnd.geode.sheet", j.as_bytes().to_vec(), j.clone(), j)
        }
        "gslides" => {
            let p = SlidesPayload {
                title: base.into(),
                slides: vec![SlidePage { heading: base.into(), body: "Add key points for this slide.".into(), bg: "#ffffff".into() }],
            };
            let j = serde_json::to_string_pretty(&p).unwrap_or_default();
            (ensure_ext(base, ".gslides"), "application/vnd.geode.slides", j.as_bytes().to_vec(), j.clone(), j)
        }
        "sheet" | "xlsx" => {
            let b = office_templates::blank_xlsx(base).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            (ensure_ext(base, ".xlsx"), "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", b, String::new(), base.into())
        }
        "slides" | "pptx" => {
            let b = office_templates::blank_pptx(base).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            (ensure_ext(base, ".pptx"), "application/vnd.openxmlformats-officedocument.presentationml.presentation", b, String::new(), base.into())
        }
        _ => {
            let b = office_templates::blank_docx(base).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            (ensure_ext(base, ".docx"), "application/vnd.openxmlformats-officedocument.wordprocessingml.document", b, String::new(), base.into())
        }
    };
    let (sha, size) = blobs::store_bytes(&st.cfg.data_dir, &raw_bytes)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let node = {
        let conn = st.db.lock().map_err(db_err)?;
        if let Some(pid) = req.parent_id.as_deref()
            && !resolve_role(&conn, &user.id, pid).is_some_and(|r| r.can_edit())
        {
            return Err(err(StatusCode::FORBIDDEN, "Parent folder read-only"));
        }
        upsert_file_node(&conn, &user, req.parent_id.as_deref(), req.drive_id.as_deref(), &filename, mime, &sha, size, &text_index)?
    };
    st.broadcast("refresh", Some(node.id.clone()), node.parent_id.clone(), "Document created");
    Ok(Json(OfficeDocResp { node, content_json }))
}

pub async fn get_office(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>) -> ApiResult<Json<OfficeDocResp>> {
    let node = {
        let conn = st.db.lock().map_err(db_err)?;
        load_node(&conn, &user.id, &id).ok_or_else(|| err(StatusCode::NOT_FOUND, "Not found"))?
    };
    let Some(sha) = node.sha256.as_deref() else {
        return Ok(Json(OfficeDocResp { node, content_json: String::new() }));
    };
    let bytes = blobs::read_all(&st.cfg.data_dir, sha).unwrap_or_default();
    let content_json = String::from_utf8_lossy(&bytes).to_string();
    Ok(Json(OfficeDocResp { node, content_json }))
}

pub async fn save_office(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>, Json(req): Json<SaveOfficeReq>) -> ApiResult<Json<OfficeDocResp>> {
    let (sha, size) = blobs::store_bytes(&st.cfg.data_dir, req.content_json.as_bytes())
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let note = req.note.unwrap_or_else(|| "Edited in Geode".into());
    let (node, vnum) = commit_version(&st, &user, &id, &sha, size, Some(&req.content_json), &note)?;
    st.collab.broadcast_doc(&id, CollabMsg::DocUpdated {
        node_id: id.clone(),
        version_num: vnum,
        author_id: user.id,
        author_name: user.name,
        size,
        updated_at: node.updated_at,
    });
    st.broadcast("refresh", Some(id), node.parent_id.clone(), "Document updated");
    Ok(Json(OfficeDocResp { node, content_json: req.content_json }))
}

pub async fn save_binary(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<FileNode>> {
    if body.is_empty() {
        return Err(err(StatusCode::BAD_REQUEST, "Empty document payload"));
    }
    let (sha, size) = blobs::store_bytes(&st.cfg.data_dir, &body)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let (node, vnum) = commit_version(&st, &user, &id, &sha, size, None, "Saved in Craft editor")?;
    st.collab.broadcast_doc(&id, CollabMsg::DocUpdated {
        node_id: id.clone(),
        version_num: vnum,
        author_id: user.id,
        author_name: user.name,
        size,
        updated_at: node.updated_at,
    });
    st.broadcast("refresh", Some(id), node.parent_id.clone(), "Document updated");
    Ok(Json(node))
}

pub async fn export_copy(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<ExportNameQuery>,
    body: Bytes,
) -> ApiResult<Json<FileNode>> {
    let clean = q.name.trim().replace(['/', '\\'], "_");
    if clean.is_empty() {
        return Err(err(StatusCode::BAD_REQUEST, "Export filename is required"));
    }
    let (parent_id, drive_id) = {
        let conn = st.db.lock().map_err(db_err)?;
        let src = load_node(&conn, &user.id, &id).ok_or_else(|| err(StatusCode::NOT_FOUND, "Not found"))?;
        if let Some(pid) = src.parent_id.as_deref()
            && !resolve_role(&conn, &user.id, pid).is_some_and(|r| r.can_edit())
        {
            return Err(err(StatusCode::FORBIDDEN, "Parent folder read-only"));
        }
        (src.parent_id, src.drive_id)
    };
    let mime = guess_mime(&clean);
    let (sha, size) = blobs::store_bytes(&st.cfg.data_dir, &body)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let node = {
        let conn = st.db.lock().map_err(db_err)?;
        upsert_file_node(&conn, &user, parent_id.as_deref(), drive_id.as_deref(), &clean, mime, &sha, size, &clean)?
    };
    st.broadcast("refresh", Some(node.id.clone()), node.parent_id.clone(), "Exported copy saved");
    Ok(Json(node))
}

fn commit_version(
    st: &AppState,
    user: &AuthUser,
    id: &str,
    sha: &str,
    size: u64,
    text_opt: Option<&str>,
    note: &str,
) -> ApiResult<(FileNode, u32)> {
    let conn = st.db.lock().map_err(db_err)?;
    let Some(r) = resolve_role(&conn, &user.id, id) else {
        return Err(err(StatusCode::NOT_FOUND, "Not found"));
    };
    if !r.can_edit() {
        return Err(err(StatusCode::FORBIDDEN, "Read-only document"));
    }
    let now = now_ts();
    let name: String = conn.query_row("SELECT name FROM nodes WHERE id = ?1", [id], |row| row.get(0)).map_err(db_err)?;
    let vnum: u32 = conn.query_row("SELECT COALESCE(MAX(version_num), 0) + 1 FROM versions WHERE node_id = ?1", [id], |row| row.get(0)).unwrap_or(1);
    if let Some(txt) = text_opt {
        conn.execute(
            "UPDATE nodes SET sha256 = ?1, size = ?2, updated_at = ?3, text_content = ?4 WHERE id = ?5",
            params![sha, size as i64, now, txt, id],
        ).map_err(db_err)?;
        db::reindex_fts(&conn, id, &name, txt);
    } else {
        conn.execute(
            "UPDATE nodes SET sha256 = ?1, size = ?2, updated_at = ?3 WHERE id = ?4",
            params![sha, size as i64, now, id],
        ).map_err(db_err)?;
    }
    conn.execute(
        "INSERT INTO versions(id, node_id, version_num, sha256, size, author_id, created_at, note)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![new_id(), id, vnum, sha, size as i64, user.id, now, note],
    ).map_err(db_err)?;
    log_activity(&conn, Some(id), &name, &user.id, "edit", &format!("v{vnum}"));
    let node = load_node(&conn, &user.id, id).ok_or_else(|| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed loading node"))?;
    Ok((node, vnum))
}
