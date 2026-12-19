//! WebDAV Class 1 endpoint for desktop/mobile mounting (HTTP Basic Auth with WebDAV App Password).
use crate::auth::authenticate_basic;
use crate::blobs;
use crate::db;
use crate::state::{db_err, new_id, now_ts, AppState};
use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::header::{AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE, WWW_AUTHENTICATE};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::Response;
use geode_shared::guess_mime;
use rusqlite::{params, Connection};

pub async fn handle_webdav(State(st): State<AppState>, req: Request) -> Response {
    let method = req.method().clone();
    if method == Method::OPTIONS {
        return Response::builder()
            .status(StatusCode::OK)
            .header("Allow", "OPTIONS, PROPFIND, GET, HEAD, PUT, MKCOL, DELETE, MOVE, COPY")
            .header("DAV", "1")
            .body(Body::empty())
            .unwrap();
    }
    let auth_hdr = req.headers().get(AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let user = {
        let Ok(conn) = st.db.lock() else {
            return Response::builder().status(StatusCode::INTERNAL_SERVER_ERROR).body(Body::empty()).unwrap();
        };
        authenticate_basic(&conn, &auth_hdr)
    };
    let Some(user) = user else {
        return Response::builder()
            .status(StatusCode::UNAUTHORIZED)
            .header(WWW_AUTHENTICATE, HeaderValue::from_static("Basic realm=\"Geode WebDAV\""))
            .body(Body::from("Unauthorized"))
            .unwrap();
    };
    let rel = req.uri().path().strip_prefix("/webdav").unwrap_or("").trim_matches('/').to_string();
    let parts: Vec<String> = if rel.is_empty() {
        vec![]
    } else {
        rel.split('/').filter(|s| !s.is_empty()).map(percent_decode).collect()
    };
    match method.as_str() {
        "PROPFIND" => dav_propfind(&st, &user.id, &parts),
        "GET" | "HEAD" => dav_get(&st, &user.id, &parts, method == Method::HEAD),
        "MKCOL" => dav_mkcol(&st, &user.id, &parts),
        "PUT" => {
            let Ok(bytes) = axum::body::to_bytes(req.into_body(), 256 * 1024 * 1024).await else {
                return status_resp(StatusCode::PAYLOAD_TOO_LARGE);
            };
            dav_put(&st, &user.id, &parts, &bytes)
        }
        "DELETE" => dav_delete(&st, &user.id, &parts),
        _ => status_resp(StatusCode::METHOD_NOT_ALLOWED),
    }
}

fn status_resp(code: StatusCode) -> Response {
    Response::builder().status(code).body(Body::empty()).unwrap()
}

fn percent_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len()
            && let (Some(hi), Some(lo)) = (hex_val(b[i + 1]), hex_val(b[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn xml_esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

type DavNode = (Option<String>, bool, Option<String>, String, i64);

fn resolve_path(conn: &Connection, user_id: &str, parts: &[String]) -> Option<DavNode> {
    if parts.is_empty() {
        return Some((None, true, None, "inode/directory".into(), 0));
    }
    let mut parent: Option<String> = None;
    for (idx, name) in parts.iter().enumerate() {
        let row: (String, i64, Option<String>, String, i64) = if let Some(pid) = parent.as_deref() {
            conn.query_row(
                "SELECT id, is_folder, sha256, mime, size FROM nodes WHERE owner_id = ?1 AND drive_id IS NULL AND parent_id = ?2 AND name = ?3 AND trashed_at IS NULL",
                params![user_id, pid, name],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            ).ok()?
        } else {
            conn.query_row(
                "SELECT id, is_folder, sha256, mime, size FROM nodes WHERE owner_id = ?1 AND drive_id IS NULL AND parent_id IS NULL AND name = ?2 AND trashed_at IS NULL",
                params![user_id, name],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            ).ok()?
        };
        if idx + 1 == parts.len() {
            return Some((Some(row.0), row.1 != 0, row.2, row.3, row.4));
        }
        if row.1 == 0 {
            return None;
        }
        parent = Some(row.0);
    }
    None
}

fn dav_propfind(st: &AppState, user_id: &str, parts: &[String]) -> Response {
    let Ok(conn) = st.db.lock().map_err(db_err) else { return status_resp(StatusCode::INTERNAL_SERVER_ERROR); };
    let Some((node_id, is_folder, _, mime, size)) = resolve_path(&conn, user_id, parts) else {
        return status_resp(StatusCode::NOT_FOUND);
    };
    let base_href = if parts.is_empty() { "/webdav/".to_string() } else { format!("/webdav/{}{}", parts.join("/"), if is_folder { "/" } else { "" }) };
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?><D:multistatus xmlns:D=\"DAV:\">");
    xml.push_str(&prop_entry(&base_href, parts.last().map(String::as_str).unwrap_or("Geode"), is_folder, &mime, size));
    if is_folder {
        let sql = if node_id.is_some() {
            "SELECT name, is_folder, mime, size FROM nodes WHERE owner_id = ?1 AND drive_id IS NULL AND parent_id = ?2 AND trashed_at IS NULL"
        } else {
            "SELECT name, is_folder, mime, size FROM nodes WHERE owner_id = ?1 AND drive_id IS NULL AND parent_id IS NULL AND trashed_at IS NULL"
        };
        if let Ok(mut stmt) = conn.prepare(sql) {
            let rows: Vec<(String, bool, String, i64)> = if let Some(pid) = node_id.as_deref() {
                stmt.query_map(params![user_id, pid], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0, r.get(2)?, r.get(3)?)))
                    .map(|it| it.flatten().collect()).unwrap_or_default()
            } else {
                stmt.query_map([user_id], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0, r.get(2)?, r.get(3)?)))
                    .map(|it| it.flatten().collect()).unwrap_or_default()
            };
            for (name, folder, cmime, csize) in rows {
                let href = format!("{base_href}{}{}", name, if folder { "/" } else { "" });
                xml.push_str(&prop_entry(&href, &name, folder, &cmime, csize));
            }
        }
    }
    xml.push_str("</D:multistatus>");
    Response::builder()
        .status(StatusCode::from_u16(207).unwrap())
        .header(CONTENT_TYPE, "application/xml; charset=utf-8")
        .body(Body::from(xml))
        .unwrap()
}

fn prop_entry(href: &str, name: &str, is_folder: bool, mime: &str, size: i64) -> String {
    let rt = if is_folder { "<D:collection/>" } else { "" };
    format!(
        "<D:response><D:href>{}</D:href><D:propstat><D:prop><D:displayname>{}</D:displayname><D:resourcetype>{rt}</D:resourcetype><D:getcontentlength>{}</D:getcontentlength><D:getcontenttype>{}</D:getcontenttype></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>",
        xml_esc(href), xml_esc(name), size.max(0), xml_esc(mime)
    )
}

fn dav_get(st: &AppState, user_id: &str, parts: &[String], head_only: bool) -> Response {
    let Ok(conn) = st.db.lock() else { return status_resp(StatusCode::INTERNAL_SERVER_ERROR); };
    let Some((_, is_folder, sha, mime, size)) = resolve_path(&conn, user_id, parts) else { return status_resp(StatusCode::NOT_FOUND); };
    if is_folder { return status_resp(StatusCode::OK); }
    let Some(h) = sha else { return status_resp(StatusCode::NOT_FOUND); };
    if head_only {
        return Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, mime)
            .header(CONTENT_LENGTH, size.max(0).to_string())
            .body(Body::empty())
            .unwrap();
    }
    let Ok(data) = blobs::read_all(&st.cfg.data_dir, &h) else { return status_resp(StatusCode::NOT_FOUND); };
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, mime)
        .header(CONTENT_LENGTH, data.len().to_string())
        .body(Body::from(data))
        .unwrap()
}

fn dav_mkcol(st: &AppState, user_id: &str, parts: &[String]) -> Response {
    let Some((name, parent_parts)) = parts.split_last() else { return status_resp(StatusCode::METHOD_NOT_ALLOWED); };
    let Ok(conn) = st.db.lock() else { return status_resp(StatusCode::INTERNAL_SERVER_ERROR); };
    let Some((parent_id, true, _, _, _)) = resolve_path(&conn, user_id, parent_parts) else { return status_resp(StatusCode::CONFLICT); };
    let id = new_id();
    let now = now_ts();
    let _ = conn.execute(
        "INSERT INTO nodes(id, owner_id, parent_id, name, is_folder, mime, size, color, created_at, updated_at)
         VALUES(?1, ?2, ?3, ?4, 1, 'application/vnd.geode.folder', 0, '#5F6368', ?5, ?5)",
        params![id, user_id, parent_id, name, now],
    );
    db::reindex_fts(&conn, &id, name, "");
    status_resp(StatusCode::CREATED)
}

fn dav_put(st: &AppState, user_id: &str, parts: &[String], bytes: &Bytes) -> Response {
    let Some((name, parent_parts)) = parts.split_last() else { return status_resp(StatusCode::BAD_REQUEST); };
    let Ok((hash, size)) = blobs::store_bytes(&st.cfg.data_dir, bytes) else { return status_resp(StatusCode::INTERNAL_SERVER_ERROR); };
    let Ok(conn) = st.db.lock() else { return status_resp(StatusCode::INTERNAL_SERVER_ERROR); };
    let Some((parent_id, true, _, _, _)) = resolve_path(&conn, user_id, parent_parts) else { return status_resp(StatusCode::CONFLICT); };
    let mime = guess_mime(name);
    let now = now_ts();
    if let Some((Some(existing_id), false, _, _, _)) = resolve_path(&conn, user_id, parts) {
        let _ = conn.execute("UPDATE nodes SET sha256 = ?1, size = ?2, updated_at = ?3 WHERE id = ?4", params![hash, size as i64, now, existing_id]);
        db::reindex_fts(&conn, &existing_id, name, "");
        return status_resp(StatusCode::NO_CONTENT);
    }
    let id = new_id();
    let _ = conn.execute(
        "INSERT INTO nodes(id, owner_id, parent_id, name, is_folder, mime, size, sha256, color, created_at, updated_at)
         VALUES(?1, ?2, ?3, ?4, 0, ?5, ?6, ?7, '#5F6368', ?8, ?8)",
        params![id, user_id, parent_id, name, mime, size as i64, hash, now],
    );
    db::reindex_fts(&conn, &id, name, "");
    status_resp(StatusCode::CREATED)
}

fn dav_delete(st: &AppState, user_id: &str, parts: &[String]) -> Response {
    let Ok(conn) = st.db.lock() else { return status_resp(StatusCode::INTERNAL_SERVER_ERROR); };
    let Some((Some(id), _, _, _, _)) = resolve_path(&conn, user_id, parts) else { return status_resp(StatusCode::NOT_FOUND); };
    let _ = conn.execute("UPDATE nodes SET trashed_at = ?1 WHERE id = ?2", params![now_ts(), id]);
    status_resp(StatusCode::NO_CONTENT)
}
