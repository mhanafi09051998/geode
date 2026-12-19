use crate::auth::AuthUser;
use crate::db;
use crate::perm::{build_breadcrumbs, drive_role, log_activity, quota_info, resolve_role};
use crate::state::{db_err, err, new_id, now_ts, ApiResult, AppState};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use geode_shared::{
    classify_kind, ColorReq, CopyReq, CreateFolderReq, FileNode, ListResp, MoveReq,
    NodeDetailResp, RenameReq, Role, StarReq,
};
use rusqlite::{params, Connection, Row};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct ListParams {
    pub view: Option<String>,
    pub parent_id: Option<String>,
    pub drive_id: Option<String>,
    pub kind: Option<String>,
    pub sort: Option<String>,
    pub dir: Option<String>,
}

pub fn row_to_node(r: &Row<'_>, role: Role) -> rusqlite::Result<FileNode> {
    let is_folder = r.get::<_, i64>(5)? != 0;
    let name: String = r.get(4)?;
    let mime: String = r.get(6)?;
    Ok(FileNode {
        id: r.get(0)?,
        owner_id: r.get(1)?,
        owner_name: r.get(13)?,
        drive_id: r.get(2)?,
        parent_id: r.get(3)?,
        kind: classify_kind(&name, &mime, is_folder),
        name,
        is_folder,
        mime,
        size: r.get::<_, i64>(7)?.max(0) as u64,
        sha256: r.get(8)?,
        color: r.get(9)?,
        starred: r.get::<_, i64>(10)? != 0,
        trashed_at: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(14)?,
        role,
    })
}

pub const NODE_SELECT: &str =
    "SELECT n.id, n.owner_id, n.drive_id, n.parent_id, n.name, n.is_folder, n.mime,
            n.size, n.sha256, n.color, n.starred, n.trashed_at, n.created_at, u.name, n.updated_at
     FROM nodes n JOIN users u ON u.id = n.owner_id";

pub fn load_node(conn: &Connection, user_id: &str, id: &str) -> Option<FileNode> {
    let role = resolve_role(conn, user_id, id)?;
    conn.query_row(&format!("{NODE_SELECT} WHERE n.id = ?1"), [id], |r| row_to_node(r, role)).ok()
}

pub async fn list_nodes(State(st): State<AppState>, user: AuthUser, Query(q): Query<ListParams>) -> ApiResult<Json<ListResp>> {
    let view = q.view.unwrap_or_else(|| "mydrive".into());
    let conn = st.db.lock().map_err(db_err)?;
    let mut items: Vec<FileNode> = Vec::new();
    match view.as_str() {
        "shared" => {
            let mut stmt = conn.prepare(&format!("{NODE_SELECT} JOIN shares s ON s.node_id = n.id WHERE s.target_user_id = ?1 AND n.trashed_at IS NULL")).map_err(db_err)?;
            let rows = stmt.query_map([&user.id], |r| r.get::<_, String>(0)).map_err(db_err)?;
            for id in rows.flatten() {
                if let Some(n) = load_node(&conn, &user.id, &id) { items.push(n); }
            }
        }
        "starred" => {
            let mut stmt = conn.prepare(&format!("{NODE_SELECT} WHERE n.starred = 1 AND n.trashed_at IS NULL")).map_err(db_err)?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(db_err)?;
            for id in rows.flatten() {
                if let Some(n) = load_node(&conn, &user.id, &id) { items.push(n); }
            }
        }
        "recent" => {
            let mut stmt = conn.prepare(&format!("{NODE_SELECT} WHERE n.is_folder = 0 AND n.trashed_at IS NULL ORDER BY n.updated_at DESC LIMIT 80")).map_err(db_err)?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(db_err)?;
            for id in rows.flatten() {
                if let Some(n) = load_node(&conn, &user.id, &id) { items.push(n); }
            }
        }
        "trash" => {
            let mut stmt = conn.prepare(&format!("{NODE_SELECT} WHERE n.owner_id = ?1 AND n.trashed_at IS NOT NULL ORDER BY n.trashed_at DESC")).map_err(db_err)?;
            let rows = stmt.query_map([&user.id], |r| row_to_node(r, Role::Owner)).map_err(db_err)?;
            items.extend(rows.flatten());
        }
        "storage" => {
            let mut stmt = conn.prepare(&format!("{NODE_SELECT} WHERE n.owner_id = ?1 AND n.drive_id IS NULL AND n.is_folder = 0 AND n.trashed_at IS NULL ORDER BY n.size DESC LIMIT 100")).map_err(db_err)?;
            let rows = stmt.query_map([&user.id], |r| row_to_node(r, Role::Owner)).map_err(db_err)?;
            items.extend(rows.flatten());
        }
        "drive" => {
            let Some(did) = q.drive_id.as_deref() else { return Err(err(StatusCode::BAD_REQUEST, "drive_id required")); };
            let Some(role) = drive_role(&conn, &user.id, did) else { return Err(err(StatusCode::FORBIDDEN, "Not a drive member")); };
            let sql = if q.parent_id.is_some() {
                format!("{NODE_SELECT} WHERE n.drive_id = ?1 AND n.parent_id = ?2 AND n.trashed_at IS NULL")
            } else {
                format!("{NODE_SELECT} WHERE n.drive_id = ?1 AND n.parent_id IS NULL AND n.trashed_at IS NULL")
            };
            let mut stmt = conn.prepare(&sql).map_err(db_err)?;
            if let Some(pid) = q.parent_id.as_deref() {
                let rows = stmt.query_map(params![did, pid], |r| row_to_node(r, role)).map_err(db_err)?;
                items.extend(rows.flatten());
            } else {
                let rows = stmt.query_map([did], |r| row_to_node(r, role)).map_err(db_err)?;
                items.extend(rows.flatten());
            }
        }
        _ => {
            if let Some(pid) = q.parent_id.as_deref() {
                let Some(role) = resolve_role(&conn, &user.id, pid) else { return Err(err(StatusCode::FORBIDDEN, "Access denied")); };
                let mut stmt = conn.prepare(&format!("{NODE_SELECT} WHERE n.parent_id = ?1 AND n.trashed_at IS NULL")).map_err(db_err)?;
                let rows = stmt.query_map([pid], |r| row_to_node(r, role)).map_err(db_err)?;
                items.extend(rows.flatten());
            } else {
                let mut stmt = conn.prepare(&format!("{NODE_SELECT} WHERE n.owner_id = ?1 AND n.drive_id IS NULL AND n.parent_id IS NULL AND n.trashed_at IS NULL")).map_err(db_err)?;
                let rows = stmt.query_map([&user.id], |r| row_to_node(r, Role::Owner)).map_err(db_err)?;
                items.extend(rows.flatten());
            }
        }
    }
    if let Some(kf) = q.kind.as_deref().filter(|k| !k.is_empty() && *k != "all") {
        let kl = kf.to_ascii_lowercase();
        items.retain(|n| format!("{:?}", n.kind).to_ascii_lowercase() == kl);
    }
    let desc = q.dir.as_deref() == Some("desc");
    items.sort_by(|a, b| {
        let ord = match q.sort.as_deref() {
            Some("size") => a.size.cmp(&b.size),
            Some("updated") => a.updated_at.cmp(&b.updated_at),
            _ => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
        };
        b.is_folder.cmp(&a.is_folder).then_with(|| if desc { ord.reverse() } else { ord })
    });
    let breadcrumbs = if matches!(view.as_str(), "mydrive" | "drive") {
        build_breadcrumbs(&conn, &user.id, q.parent_id.as_deref(), q.drive_id.as_deref())
    } else {
        vec![]
    };
    let quota = quota_info(&conn, &user.id, &st.cfg.data_dir, st.cfg.default_quota_bytes);
    Ok(Json(ListResp { view, parent_id: q.parent_id, drive_id: q.drive_id, breadcrumbs, items, quota }))
}

pub async fn get_node(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>) -> ApiResult<Json<NodeDetailResp>> {
    let conn = st.db.lock().map_err(db_err)?;
    let Some(node) = load_node(&conn, &user.id, &id) else {
        return Err(err(StatusCode::NOT_FOUND, "File not found"));
    };
    let breadcrumbs = build_breadcrumbs(&conn, &user.id, node.parent_id.as_deref(), node.drive_id.as_deref());
    let shares = crate::sharing::list_shares_inner(&conn, &id);
    let links = crate::sharing::list_links_inner(&conn, &id);
    Ok(Json(NodeDetailResp { node, breadcrumbs, shares, links }))
}

pub async fn create_folder(State(st): State<AppState>, user: AuthUser, Json(req): Json<CreateFolderReq>) -> ApiResult<Json<FileNode>> {
    let name = req.name.trim();
    if name.is_empty() || name.contains('/') || name.contains('\\') {
        return Err(err(StatusCode::BAD_REQUEST, "Invalid folder name"));
    }
    let id = new_id();
    let now = now_ts();
    let color = req.color.unwrap_or_else(|| "#5F6368".into());
    let node = {
        let conn = st.db.lock().map_err(db_err)?;
        if let Some(pid) = req.parent_id.as_deref() {
            let Some(r) = resolve_role(&conn, &user.id, pid) else { return Err(err(StatusCode::FORBIDDEN, "Parent denied")); };
            if !r.can_edit() { return Err(err(StatusCode::FORBIDDEN, "Read-only folder")); }
        } else if let Some(did) = req.drive_id.as_deref() {
            let Some(r) = drive_role(&conn, &user.id, did) else { return Err(err(StatusCode::FORBIDDEN, "Drive denied")); };
            if !r.can_edit() { return Err(err(StatusCode::FORBIDDEN, "Read-only drive")); }
        }
        conn.execute(
            "INSERT INTO nodes(id, owner_id, drive_id, parent_id, name, is_folder, mime, size, color, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, 1, 'application/vnd.geode.folder', 0, ?6, ?7, ?7)",
            params![id, user.id, req.drive_id, req.parent_id, name, color, now],
        ).map_err(db_err)?;
        db::reindex_fts(&conn, &id, name, "");
        log_activity(&conn, Some(&id), name, &user.id, "create_folder", "");
        load_node(&conn, &user.id, &id).unwrap()
    };
    st.broadcast("refresh", Some(node.id.clone()), node.parent_id.clone(), "Folder created");
    Ok(Json(node))
}

pub async fn rename_node(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>, Json(req): Json<RenameReq>) -> ApiResult<Json<FileNode>> {
    let name = req.name.trim();
    if name.is_empty() || name.contains('/') || name.contains('\\') {
        return Err(err(StatusCode::BAD_REQUEST, "Invalid name"));
    }
    let node = {
        let conn = st.db.lock().map_err(db_err)?;
        let Some(r) = resolve_role(&conn, &user.id, &id) else { return Err(err(StatusCode::NOT_FOUND, "Not found")); };
        if !r.can_edit() { return Err(err(StatusCode::FORBIDDEN, "Read-only")); }
        let txt: String = conn.query_row("SELECT text_content FROM nodes WHERE id = ?1", [&id], |row| row.get(0)).unwrap_or_default();
        conn.execute("UPDATE nodes SET name = ?1, updated_at = ?2 WHERE id = ?3", params![name, now_ts(), id]).map_err(db_err)?;
        db::reindex_fts(&conn, &id, name, &txt);
        log_activity(&conn, Some(&id), name, &user.id, "rename", name);
        load_node(&conn, &user.id, &id).unwrap()
    };
    st.broadcast("refresh", Some(id), node.parent_id.clone(), "Renamed");
    Ok(Json(node))
}

pub async fn move_node(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>, Json(req): Json<MoveReq>) -> ApiResult<Json<FileNode>> {
    if req.parent_id.as_deref() == Some(id.as_str()) {
        return Err(err(StatusCode::BAD_REQUEST, "Cannot move folder into itself"));
    }
    let node = {
        let conn = st.db.lock().map_err(db_err)?;
        let Some(r) = resolve_role(&conn, &user.id, &id) else { return Err(err(StatusCode::NOT_FOUND, "Not found")); };
        if !r.can_edit() { return Err(err(StatusCode::FORBIDDEN, "Read-only")); }
        if let Some(pid) = req.parent_id.as_deref() {
            let Some(pr) = resolve_role(&conn, &user.id, pid) else { return Err(err(StatusCode::FORBIDDEN, "Target denied")); };
            if !pr.can_edit() { return Err(err(StatusCode::FORBIDDEN, "Target read-only")); }
        }
        conn.execute("UPDATE nodes SET parent_id = ?1, drive_id = ?2, updated_at = ?3 WHERE id = ?4", params![req.parent_id, req.drive_id, now_ts(), id]).map_err(db_err)?;
        let n = load_node(&conn, &user.id, &id).unwrap();
        log_activity(&conn, Some(&id), &n.name, &user.id, "move", "");
        n
    };
    st.broadcast("refresh", Some(id), node.parent_id.clone(), "Moved");
    Ok(Json(node))
}

pub async fn copy_node(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>, Json(req): Json<CopyReq>) -> ApiResult<Json<FileNode>> {
    let new_id_s = new_id();
    let now = now_ts();
    let node = {
        let conn = st.db.lock().map_err(db_err)?;
        let Some(orig) = load_node(&conn, &user.id, &id) else { return Err(err(StatusCode::NOT_FOUND, "Not found")); };
        if orig.is_folder { return Err(err(StatusCode::BAD_REQUEST, "Folder copy is not supported directly")); }
        let name = req.name.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| format!("Copy of {}", orig.name));
        let pid = req.parent_id.or(orig.parent_id);
        let did = req.drive_id.or(orig.drive_id);
        let txt: String = conn.query_row("SELECT text_content FROM nodes WHERE id = ?1", [&id], |r| r.get(0)).unwrap_or_default();
        conn.execute(
            "INSERT INTO nodes(id, owner_id, drive_id, parent_id, name, is_folder, mime, size, sha256, color, starred, created_at, updated_at, text_content)
             VALUES(?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?8, ?9, 0, ?10, ?10, ?11)",
            params![new_id_s, user.id, did, pid, name, orig.mime, orig.size as i64, orig.sha256, orig.color, now, txt],
        ).map_err(db_err)?;
        db::reindex_fts(&conn, &new_id_s, &name, &txt);
        log_activity(&conn, Some(&new_id_s), &name, &user.id, "copy", &orig.name);
        load_node(&conn, &user.id, &new_id_s).unwrap()
    };
    st.broadcast("refresh", Some(node.id.clone()), node.parent_id.clone(), "Copied");
    Ok(Json(node))
}

pub async fn star_node(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>, Json(req): Json<StarReq>) -> ApiResult<Json<FileNode>> {
    let conn = st.db.lock().map_err(db_err)?;
    if resolve_role(&conn, &user.id, &id).is_none() { return Err(err(StatusCode::NOT_FOUND, "Not found")); }
    conn.execute("UPDATE nodes SET starred = ?1 WHERE id = ?2", params![i64::from(req.starred), id]).map_err(db_err)?;
    Ok(Json(load_node(&conn, &user.id, &id).unwrap()))
}

pub async fn color_node(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>, Json(req): Json<ColorReq>) -> ApiResult<Json<FileNode>> {
    let conn = st.db.lock().map_err(db_err)?;
    let Some(r) = resolve_role(&conn, &user.id, &id) else { return Err(err(StatusCode::NOT_FOUND, "Not found")); };
    if !r.can_edit() { return Err(err(StatusCode::FORBIDDEN, "Read-only")); }
    let color: String = req.color.chars().filter(|c| c.is_ascii_hexdigit() || *c == '#').take(9).collect();
    conn.execute("UPDATE nodes SET color = ?1 WHERE id = ?2", params![color, id]).map_err(db_err)?;
    Ok(Json(load_node(&conn, &user.id, &id).unwrap()))
}
