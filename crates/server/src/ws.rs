//! Live WebSocket event stream for real-time file list updates across tabs/clients.
use crate::auth::{extract_token, lookup_session};
use crate::state::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;

pub async fn ws_handler(ws: WebSocketUpgrade, State(st): State<AppState>, parts: Parts) -> Response {
    let Some(tok) = extract_token(&parts) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let ok = st.db.lock().ok().and_then(|c| lookup_session(&c, &tok)).is_some();
    if !ok {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    ws.on_upgrade(move |socket| run_socket(socket, st))
}

async fn run_socket(mut socket: WebSocket, st: AppState) {
    let mut rx = st.events.subscribe();
    loop {
        tokio::select! {
            ev = rx.recv() => {
                match ev {
                    Ok(item) => {
                        if let Ok(json) = serde_json::to_string(&item)
                            && socket.send(Message::Text(json.into())).await.is_err() {
                                break;
                            }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            msg = socket.next() => {
                if msg.is_none() || matches!(msg, Some(Ok(Message::Close(_))) | Some(Err(_))) {
                    break;
                }
            }
        }
    }
}
