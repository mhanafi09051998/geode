use crate::collab::CollabHub;
use crate::config::Config;
use crate::mail::Mailer;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use geode_shared::WsEvent;
use rusqlite::Connection;
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub db: Arc<Mutex<Connection>>,
    pub events: broadcast::Sender<WsEvent>,
    pub wopi_secret: Arc<[u8; 32]>,
    pub mailer: Arc<Mailer>,
    pub collab: Arc<CollabHub>,
}

impl AppState {
    pub fn broadcast(&self, kind: &str, node_id: Option<String>, parent_id: Option<String>, msg: &str) {
        let _ = self.events.send(WsEvent {
            kind: kind.to_string(),
            node_id,
            parent_id,
            message: msg.to_string(),
        });
    }
}

pub fn now_ts() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn new_id() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("OS CSPRNG");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn new_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("OS CSPRNG");
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

pub fn err(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "error": msg.into() }))).into_response()
}

pub fn db_err(e: impl std::fmt::Display) -> Response {
    tracing::error!("database error: {e}");
    err(StatusCode::INTERNAL_SERVER_ERROR, "Internal database error")
}

pub type ApiResult<T> = Result<T, Response>;
