//! Live document collaboration rooms (WebSocket presence, editing indicator, real-time events).
use crate::auth::{extract_token, lookup_session};
use crate::perm::resolve_role;
use crate::state::{new_id, AppState};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use geode_shared::{CollabMsg, CollabPeer, Role};
use std::collections::HashMap;
use std::sync::Mutex;
use tokio::sync::broadcast;

const PALETTE: [&str; 6] = [
    "#1f66d1", "#0f766e", "#b45309", "#be185d", "#6d28d9", "#1d4ed8",
];

fn peer_color(user_id: &str) -> String {
    let sum: usize = user_id.bytes().map(usize::from).sum();
    PALETTE[sum % PALETTE.len()].to_string()
}

struct DocRoom {
    peers: HashMap<String, CollabPeer>,
    tx: broadcast::Sender<CollabMsg>,
}

#[derive(Default)]
pub struct CollabHub {
    rooms: Mutex<HashMap<String, DocRoom>>,
}

impl CollabHub {
    pub fn new() -> Self {
        Self::default()
    }

    fn join(&self, node_id: &str, conn_id: String, peer: CollabPeer) -> (broadcast::Receiver<CollabMsg>, Vec<CollabPeer>) {
        let mut rooms = self.rooms.lock().unwrap_or_else(|e| e.into_inner());
        let room = rooms.entry(node_id.to_string()).or_insert_with(|| {
            let (tx, _) = broadcast::channel(64);
            DocRoom { peers: HashMap::new(), tx }
        });
        room.peers.insert(conn_id, peer);
        let list = snapshot_peers(&room.peers);
        let rx = room.tx.subscribe();
        let _ = room.tx.send(CollabMsg::Presence { peers: list.clone() });
        (rx, list)
    }

    fn leave(&self, node_id: &str, conn_id: &str) {
        let mut rooms = self.rooms.lock().unwrap_or_else(|e| e.into_inner());
        let remove = if let Some(room) = rooms.get_mut(node_id) {
            room.peers.remove(conn_id);
            let list = snapshot_peers(&room.peers);
            let _ = room.tx.send(CollabMsg::Presence { peers: list });
            room.peers.is_empty()
        } else {
            false
        };
        if remove {
            rooms.remove(node_id);
        }
    }

    fn set_editing(&self, node_id: &str, conn_id: &str, active: bool) {
        let mut rooms = self.rooms.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(room) = rooms.get_mut(node_id)
            && let Some(peer) = room.peers.get_mut(conn_id)
            && peer.editing != active
        {
            peer.editing = active;
            let list = snapshot_peers(&room.peers);
            let _ = room.tx.send(CollabMsg::Presence { peers: list });
        }
    }

    pub fn broadcast_doc(&self, node_id: &str, msg: CollabMsg) {
        let rooms = self.rooms.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(room) = rooms.get(node_id) {
            let _ = room.tx.send(msg);
        }
    }
}

fn snapshot_peers(map: &HashMap<String, CollabPeer>) -> Vec<CollabPeer> {
    let mut out: Vec<CollabPeer> = map.values().cloned().collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

pub async fn doc_ws_handler(
    ws: WebSocketUpgrade,
    State(st): State<AppState>,
    Path(node_id): Path<String>,
    parts: Parts,
) -> Response {
    let Some(tok) = extract_token(&parts) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let auth = st.db.lock().ok().and_then(|conn| {
        let user = lookup_session(&conn, &tok)?;
        let role = resolve_role(&conn, &user.id, &node_id)?;
        Some((user, role))
    });
    let Some((user, role)) = auth else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let peer = CollabPeer {
        user_id: user.id.clone(),
        name: user.name,
        email: user.email,
        color: peer_color(&user.id),
        role,
        editing: false,
    };
    ws.on_upgrade(move |socket| run_doc_socket(socket, st, node_id, peer, role))
}

async fn run_doc_socket(mut socket: WebSocket, st: AppState, node_id: String, peer: CollabPeer, role: Role) {
    let conn_id = new_id();
    let (mut rx, initial) = st.collab.join(&node_id, conn_id.clone(), peer);
    if let Ok(text) = serde_json::to_string(&CollabMsg::Presence { peers: initial }) {
        let _ = socket.send(Message::Text(text.into())).await;
    }
    loop {
        tokio::select! {
            ev = rx.recv() => {
                match ev {
                    Ok(msg) => {
                        if let Ok(text) = serde_json::to_string(&msg)
                            && socket.send(Message::Text(text.into())).await.is_err()
                        {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            incoming = socket.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if role.can_edit()
                            && let Ok(CollabMsg::Editing { active }) = serde_json::from_str::<CollabMsg>(&text)
                        {
                            st.collab.set_editing(&node_id, &conn_id, active);
                        }
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    _ => {}
                }
            }
        }
    }
    st.collab.leave(&node_id, &conn_id);
}
