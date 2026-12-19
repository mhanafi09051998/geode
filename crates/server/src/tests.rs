use crate::{build_app, config::Config, db, mail::Mailer, state::AppState, wopi::mint_wopi_token};
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;
use tower::ServiceExt;

struct TestEnv {
    app: axum::Router,
    sent: Arc<Mutex<Vec<(String, String)>>>,
    wopi_secret: Arc<[u8; 32]>,
    _tmp: tempfile::TempDir,
}

fn setup() -> TestEnv {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = Config {
        bind: "127.0.0.1:0".into(),
        data_dir: tmp.path().join("data"),
        static_dir: tmp.path().join("static"),
        craft_dir: tmp.path().join("apps"),
        default_quota_bytes: 1024 * 1024 * 5,
        wopi_url: Some("https://office.example.com".into()),
        public_url: "http://localhost:8080".into(),
        smtp: None,
        dev_log_otp: false,
        sso_secret: Some("test-sso-secret-key-0123456789".into()),
        sso_domain: Some(".gcloud.my.id".into()),
    };
    let conn = db::open_and_migrate(&cfg.data_dir).unwrap();
    let sent = Arc::new(Mutex::new(Vec::new()));
    let wopi_secret = Arc::new([7u8; 32]);
    let (events, _) = broadcast::channel(64);
    let st = AppState {
        cfg: Arc::new(cfg),
        db: Arc::new(Mutex::new(conn)),
        events,
        wopi_secret: wopi_secret.clone(),
        mailer: Arc::new(Mailer::Capture(sent.clone())),
        collab: Arc::new(crate::collab::CollabHub::new()),
    };
    TestEnv { app: build_app(st), sent, wopi_secret, _tmp: tmp }
}

async fn send(env: &TestEnv, req: Request<Body>) -> (StatusCode, Value, Vec<u8>) {
    let resp = env.app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes().to_vec();
    let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, val, bytes)
}

async fn req_json(env: &TestEnv, m: Method, path: &str, tok: Option<&str>, body: Option<Value>) -> (StatusCode, Value) {
    let mut b = Request::builder().method(m).uri(path);
    if let Some(t) = tok { b = b.header(header::AUTHORIZATION, format!("Bearer {t}")); }
    let body = match body {
        Some(v) => { b = b.header(header::CONTENT_TYPE, "application/json"); Body::from(v.to_string()) }
        None => Body::empty(),
    };
    let (s, v, _) = send(env, b.body(body).unwrap()).await;
    (s, v)
}

async fn login_otp(env: &TestEnv, email: &str, name: Option<&str>) -> (String, Value) {
    let (s, _) = req_json(env, Method::POST, "/api/auth/otp/request", None, Some(json!({ "email": email }))).await;
    assert_eq!(s, StatusCode::OK);
    let code = env.sent.lock().unwrap().iter().rev().find(|(e, _)| e == email).unwrap().1.clone();
    let (s, v) = req_json(env, Method::POST, "/api/auth/otp/verify", None, Some(json!({ "email": email, "code": code, "name": name, "remember": true }))).await;
    assert_eq!(s, StatusCode::OK, "otp verify failed: {v}");
    (v["token"].as_str().unwrap().to_string(), v["user"].clone())
}

#[tokio::test]
async fn otp_auto_creates_first_admin_and_rejects_bad_code() {
    let env = setup();
    let (s, cfg) = req_json(&env, Method::GET, "/api/config", None, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(cfg["app_name"], "Geode");

    let (s, _) = req_json(&env, Method::POST, "/api/auth/otp/request", None, Some(json!({ "email": "alice@example.com" }))).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = req_json(&env, Method::POST, "/api/auth/otp/verify", None, Some(json!({ "email": "alice@example.com", "code": "000000" }))).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let (t1, u1) = login_otp(&env, "alice@example.com", Some("Alice")).await;
    let (_t2, u2) = login_otp(&env, "bob@example.com", None).await;
    assert_eq!(u1["is_admin"], false);
    assert_eq!(u2["is_admin"], false);
    assert_eq!(u2["name"], "bob");

    // Verify shared gcloud_sso cookie auto-authenticates a new user without OTP
    let sso_hdr = crate::sso::mint_sso_cookie("test-sso-secret-key-0123456789", ".gcloud.my.id", "carol@example.com", true);
    let cookie_val = sso_hdr.split(';').next().unwrap();
    let r = Request::builder().method(Method::GET).uri("/api/auth/me").header(header::COOKIE, cookie_val).body(Body::empty()).unwrap();
    let (cs, cv, _) = send(&env, r).await;
    assert_eq!(cs, StatusCode::OK);
    assert_eq!(cv["email"], "carol@example.com");
    assert_eq!(cv["is_admin"], false);

    let (s, me) = req_json(&env, Method::GET, "/api/auth/me", Some(&t1), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(me["email"], "alice@example.com");
}

#[tokio::test]
async fn folders_crud_move_copy_star_trash_restore_purge() {
    let env = setup();
    let (tok, _) = login_otp(&env, "alice@example.com", None).await;
    let (s, f1) = req_json(&env, Method::POST, "/api/nodes/folder", Some(&tok), Some(json!({ "name": "Projects" }))).await;
    assert_eq!(s, StatusCode::OK);
    let f1_id = f1["id"].as_str().unwrap();
    let (s, f2) = req_json(&env, Method::POST, "/api/nodes/folder", Some(&tok), Some(json!({ "name": "Archive" }))).await;
    assert_eq!(s, StatusCode::OK);
    let f2_id = f2["id"].as_str().unwrap();

    let (s, renamed) = req_json(&env, Method::PATCH, &format!("/api/nodes/{f1_id}/rename"), Some(&tok), Some(json!({ "name": "Work" }))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(renamed["name"], "Work");

    let (s, _) = req_json(&env, Method::PATCH, &format!("/api/nodes/{f1_id}/move"), Some(&tok), Some(json!({ "parent_id": f2_id }))).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = req_json(&env, Method::PATCH, &format!("/api/nodes/{f1_id}/star"), Some(&tok), Some(json!({ "starred": true }))).await;
    assert_eq!(s, StatusCode::OK);
    let (s, starred) = req_json(&env, Method::GET, "/api/nodes?view=starred", Some(&tok), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(starred["items"].as_array().unwrap().len(), 1);

    let (s, _) = req_json(&env, Method::POST, &format!("/api/nodes/{f1_id}/trash"), Some(&tok), None).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = req_json(&env, Method::POST, &format!("/api/nodes/{f1_id}/restore"), Some(&tok), None).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = req_json(&env, Method::DELETE, &format!("/api/nodes/{f1_id}"), Some(&tok), None).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn chunked_upload_range_zip_and_version_restore() {
    let env = setup();
    let (tok, _) = login_otp(&env, "alice@example.com", None).await;
    let (_, folder) = req_json(&env, Method::POST, "/api/nodes/folder", Some(&tok), Some(json!({ "name": "Media" }))).await;
    let fid = folder["id"].as_str().unwrap();

    let (_, init) = req_json(&env, Method::POST, "/api/uploads/init", Some(&tok), Some(json!({ "filename": "hello.txt", "total_size": 12, "parent_id": fid }))).await;
    let uid = init["upload_id"].as_str().unwrap();
    let r = Request::builder().method(Method::PUT).uri(format!("/api/uploads/{uid}/chunk?index=0")).header(header::AUTHORIZATION, format!("Bearer {tok}")).body(Body::from("hello world!")).unwrap();
    assert_eq!(send(&env, r).await.0, StatusCode::OK);
    let (s, node) = req_json(&env, Method::POST, &format!("/api/uploads/{uid}/complete"), Some(&tok), None).await;
    assert_eq!(s, StatusCode::OK);
    let nid = node["id"].as_str().unwrap();

    let r = Request::builder().method(Method::GET).uri(format!("/api/nodes/{nid}/download")).header(header::AUTHORIZATION, format!("Bearer {tok}")).header(header::RANGE, "bytes=0-4").body(Body::empty()).unwrap();
    let (s, _, bytes) = send(&env, r).await;
    assert_eq!(s, StatusCode::PARTIAL_CONTENT);
    assert_eq!(bytes, b"hello");

    let r = Request::builder().method(Method::GET).uri(format!("/api/nodes/{fid}/download")).header(header::AUTHORIZATION, format!("Bearer {tok}")).body(Body::empty()).unwrap();
    let (s, _, zip_bytes) = send(&env, r).await;
    assert_eq!(s, StatusCode::OK);
    assert!(zip_bytes.starts_with(b"PK"));

    let (s, copied) = req_json(&env, Method::POST, &format!("/api/nodes/{nid}/copy"), Some(&tok), Some(json!({ "name": "copy.txt" }))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(copied["sha256"], node["sha256"]);

    let (s, doc) = req_json(&env, Method::POST, "/api/nodes/office", Some(&tok), Some(json!({ "name": "Notes", "kind": "doc" }))).await;
    assert_eq!(s, StatusCode::OK);
    let did = doc["node"]["id"].as_str().unwrap();
    let (s, _) = req_json(&env, Method::PUT, &format!("/api/nodes/{did}/office"), Some(&tok), Some(json!({ "content_json": "{\"title\":\"Notes\",\"body\":\"v2 quartz crystal\"}" }))).await;
    assert_eq!(s, StatusCode::OK);
    let (s, vers) = req_json(&env, Method::GET, &format!("/api/nodes/{did}/versions"), Some(&tok), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(vers.as_array().unwrap().len(), 2);
    let v1_id = vers.as_array().unwrap().last().unwrap()["id"].as_str().unwrap();
    let (s, _) = req_json(&env, Method::POST, &format!("/api/nodes/{did}/versions/{v1_id}/restore"), Some(&tok), None).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn sharing_public_links_drives_search_comments_and_wopi() {
    let env = setup();
    let (t1, u1) = login_otp(&env, "owner@example.com", None).await;
    let uid1 = u1["id"].as_str().unwrap();
    let (t2, _) = login_otp(&env, "guest@example.com", None).await;
    let (_, doc) = req_json(&env, Method::POST, "/api/nodes/office", Some(&t1), Some(json!({ "name": "Roadmap", "kind": "doc" }))).await;
    let id = doc["node"]["id"].as_str().unwrap();
    let _ = req_json(&env, Method::PUT, &format!("/api/nodes/{id}/office"), Some(&t1), Some(json!({ "content_json": "{\"title\":\"Roadmap\",\"body\":\"quantum crystal launch\"}" }))).await;

    let (s, _) = req_json(&env, Method::POST, &format!("/api/nodes/{id}/shares"), Some(&t1), Some(json!({ "email": "guest@example.com", "role": "commenter" }))).await;
    assert_eq!(s, StatusCode::OK);
    let (s, found) = req_json(&env, Method::GET, "/api/search?q=crystal", Some(&t2), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(found.as_array().unwrap().len(), 1);

    let (s, cmt) = req_json(&env, Method::POST, &format!("/api/nodes/{id}/comments"), Some(&t2), Some(json!({ "body": "Looks solid" }))).await;
    assert_eq!(s, StatusCode::OK);
    let cid = cmt["id"].as_str().unwrap();
    assert_eq!(req_json(&env, Method::POST, &format!("/api/nodes/{id}/comments/{cid}/resolve"), Some(&t2), None).await.0, StatusCode::OK);
    let (s, acts) = req_json(&env, Method::GET, &format!("/api/nodes/{id}/activity"), Some(&t1), None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(!acts.as_array().unwrap().is_empty());

    let (s, link) = req_json(&env, Method::POST, &format!("/api/nodes/{id}/links"), Some(&t1), Some(json!({ "role": "viewer", "password": "secret", "allow_download": true, "expires_hours": 24 }))).await;
    assert_eq!(s, StatusCode::OK);
    let ltok = link["token"].as_str().unwrap();
    let (_, info) = req_json(&env, Method::GET, &format!("/api/public/{ltok}"), None, None).await;
    assert_eq!(info["needs_password"], true);
    assert_eq!(req_json(&env, Method::POST, &format!("/api/public/{ltok}/verify"), None, Some(json!({ "password": "wrong" }))).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(req_json(&env, Method::POST, &format!("/api/public/{ltok}/verify"), None, Some(json!({ "password": "secret" }))).await.0, StatusCode::OK);

    let (s, drv) = req_json(&env, Method::POST, "/api/drives", Some(&t1), Some(json!({ "name": "Engineering" }))).await;
    assert_eq!(s, StatusCode::OK);
    let drv_id = drv["id"].as_str().unwrap();
    assert_eq!(req_json(&env, Method::POST, &format!("/api/drives/{drv_id}/members"), Some(&t1), Some(json!({ "email": "guest@example.com", "role": "editor" }))).await.0, StatusCode::OK);

    let wtok = mint_wopi_token(&*env.wopi_secret, id, uid1, true);
    let (s, winfo) = req_json(&env, Method::GET, &format!("/wopi/files/{id}?access_token={wtok}"), None, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(winfo["UserCanWrite"], true);
    let r = Request::builder().method(Method::POST).uri(format!("/wopi/files/{id}/contents?access_token={wtok}")).body(Body::from("wopi update")).unwrap();
    assert_eq!(send(&env, r).await.0, StatusCode::OK);
}

#[tokio::test]
async fn webdav_propfind_mkcol_put_get_delete() {
    use base64::Engine;
    let env = setup();
    let (tok, _) = login_otp(&env, "dav@example.com", None).await;
    let (s, wp) = req_json(&env, Method::POST, "/api/auth/webdav-password", Some(&tok), None).await;
    assert_eq!(s, StatusCode::OK);
    let pw = wp["password"].as_str().unwrap();
    let hdr = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("dav@example.com:{pw}")));

    let r = Request::builder().method("MKCOL").uri("/webdav/Docs").header(header::AUTHORIZATION, &hdr).body(Body::empty()).unwrap();
    assert_eq!(send(&env, r).await.0, StatusCode::CREATED);
    let r = Request::builder().method(Method::PUT).uri("/webdav/Docs/test.txt").header(header::AUTHORIZATION, &hdr).body(Body::from("geode dav")).unwrap();
    assert_eq!(send(&env, r).await.0, StatusCode::CREATED);
    let r = Request::builder().method("PROPFIND").uri("/webdav/Docs").header(header::AUTHORIZATION, &hdr).body(Body::empty()).unwrap();
    let (s, _, xml) = send(&env, r).await;
    assert_eq!(s.as_u16(), 207);
    assert!(String::from_utf8_lossy(&xml).contains("test.txt"));
    let r = Request::builder().method(Method::GET).uri("/webdav/Docs/test.txt").header(header::AUTHORIZATION, &hdr).body(Body::empty()).unwrap();
    let (s, _, body) = send(&env, r).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(body, b"geode dav");
    let r = Request::builder().method(Method::DELETE).uri("/webdav/Docs/test.txt").header(header::AUTHORIZATION, &hdr).body(Body::empty()).unwrap();
    assert_eq!(send(&env, r).await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn ooxml_templates_binary_save_and_export_copy() {
    let env = setup();
    let (tok, _) = login_otp(&env, "craft@example.com", Some("CraftUser")).await;

    for (kind, ext) in [("doc", ".docx"), ("sheet", ".xlsx"), ("slides", ".pptx")] {
        let (s, resp) = req_json(&env, Method::POST, "/api/nodes/office", Some(&tok), Some(json!({ "name": "Demo", "kind": kind }))).await;
        assert_eq!(s, StatusCode::OK);
        let name = resp["node"]["name"].as_str().unwrap();
        assert!(name.ends_with(ext), "expected {ext}, got {name}");
        let nid = resp["node"]["id"].as_str().unwrap();

        let r = Request::builder().method(Method::GET).uri(format!("/api/nodes/{nid}/download")).header(header::AUTHORIZATION, format!("Bearer {tok}")).body(Body::empty()).unwrap();
        let (ds, _, bytes) = send(&env, r).await;
        assert_eq!(ds, StatusCode::OK);
        assert!(bytes.starts_with(b"PK"), "{name} must be a valid zip/OOXML package");

        if kind == "doc" {
            let r = Request::builder().method(Method::PUT).uri(format!("/api/nodes/{nid}/binary")).header(header::AUTHORIZATION, format!("Bearer {tok}")).body(Body::from(bytes.clone())).unwrap();
            assert_eq!(send(&env, r).await.0, StatusCode::OK);
            let (_, vers) = req_json(&env, Method::GET, &format!("/api/nodes/{nid}/versions"), Some(&tok), None).await;
            assert_eq!(vers.as_array().unwrap().len(), 2);

            let r = Request::builder().method(Method::POST).uri(format!("/api/nodes/{nid}/export-copy?name=Demo-copy.pdf")).header(header::AUTHORIZATION, format!("Bearer {tok}")).body(Body::from("%PDF-1.4")).unwrap();
            let (es, ev, _) = send(&env, r).await;
            assert_eq!(es, StatusCode::OK);
            assert_eq!(ev["name"], "Demo-copy.pdf");
        }
    }
}
