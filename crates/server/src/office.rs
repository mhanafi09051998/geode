//! Native Geode Docs (.gdoc), Sheets (.gsheet), and Slides (.gslides) backend endpoints.
use crate::auth::AuthUser;
use crate::blobs;
use crate::db;
use crate::files::load_node;
use crate::perm::{log_activity, resolve_role};
use crate::state::{db_err, err, new_id, now_ts, ApiResult, AppState};
use crate::upload::upsert_file_node;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use geode_shared::{
    CreateOfficeReq, DocPayload, OfficeDocResp, SaveOfficeReq, SheetPayload, SlidePage,
    SlidesPayload,
};
use rusqlite::params;

pub async fn create_office(State(st): State<AppState>, user: AuthUser, Json(req): Json<CreateOfficeReq>) -> ApiResult<Json<OfficeDocResp>> {
    let base = req.name.trim();
    if base.is_empty() {
        return Err(err(StatusCode::BAD_REQUEST, "Name is required"));
    }
    let (ext, mime, content_json) = match req.kind.to_ascii_lowercase().as_str() {
        "sheet" | "gsheet" => {
            let p = SheetPayload {
                title: base.to_string(),
                rows: (0..12).map(|_| (0..6).map(|_| String::new()).collect()).collect(),
            };
            (".gsheet", "application/vnd.geode.sheet", serde_json::to_string_pretty(&p).unwrap())
        }
        "slides" | "gslides" => {
            let p = SlidesPayload {
                title: base.to_string(),
                slides: vec![SlidePage {
                    heading: base.to_string(),
                    body: "Add key points for this slide.".into(),
                    bg: "#ffffff".into(),
                }],
            };
            (".gslides", "application/vnd.geode.slides", serde_json::to_string_pretty(&p).unwrap())
        }
        _ => {
            let p = DocPayload {
                title: base.to_string(),
                body: format!("# {base}\n\nStart writing here."),
            };
            (".gdoc", "application/vnd.geode.doc", serde_json::to_string_pretty(&p).unwrap())
        }
    };
    let filename = if base.to_ascii_lowercase().ends_with(ext) {
        base.to_string()
    } else {
        format!("{base}{ext}")
    };
    let (sha, size) = blobs::store_bytes(&st.cfg.data_dir, content_json.as_bytes())
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let node = {
        let conn = st.db.lock().map_err(db_err)?;
        if let Some(pid) = req.parent_id.as_deref()
            && !resolve_role(&conn, &user.id, pid).is_some_and(|r| r.can_edit()) {
                return Err(err(StatusCode::FORBIDDEN, "Parent folder read-only"));
            }
        upsert_file_node(&conn, &user, req.parent_id.as_deref(), req.drive_id.as_deref(), &filename, mime, &sha, size, &content_json)?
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
    let node = {
        let conn = st.db.lock().map_err(db_err)?;
        let Some(r) = resolve_role(&conn, &user.id, &id) else {
            return Err(err(StatusCode::NOT_FOUND, "Not found"));
        };
        if !r.can_edit() {
            return Err(err(StatusCode::FORBIDDEN, "Read-only document"));
        }
        let now = now_ts();
        let name: String = conn.query_row("SELECT name FROM nodes WHERE id = ?1", [&id], |row| row.get(0)).map_err(db_err)?;
        let vnum: u32 = conn.query_row("SELECT COALESCE(MAX(version_num), 0) + 1 FROM versions WHERE node_id = ?1", [&id], |row| row.get(0)).unwrap_or(1);
        conn.execute(
            "UPDATE nodes SET sha256 = ?1, size = ?2, updated_at = ?3, text_content = ?4 WHERE id = ?5",
            params![sha, size as i64, now, req.content_json, id],
        ).map_err(db_err)?;
        let note = req.note.unwrap_or_else(|| "Edited in Geode".into());
        conn.execute(
            "INSERT INTO versions(id, node_id, version_num, sha256, size, author_id, created_at, note)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![new_id(), id, vnum, sha, size as i64, user.id, now, note],
        ).map_err(db_err)?;
        db::reindex_fts(&conn, &id, &name, &req.content_json);
        log_activity(&conn, Some(&id), &name, &user.id, "edit", &format!("v{vnum}"));
        load_node(&conn, &user.id, &id).unwrap()
    };
    st.broadcast("refresh", Some(id), node.parent_id.clone(), "Document updated");
    Ok(Json(OfficeDocResp { node, content_json: req.content_json }))
}
