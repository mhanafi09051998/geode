use crate::api::{get_bytes, get_token, post_bytes, put_bytes};
use crate::components::collab_panel::CollabPanel;
use crate::components::icons::SvgIcon;
use crate::state::{ActiveModal, AppCtx};
use geode_shared::{CollabMsg, CollabPeer, CommentItem, FileNode, NodeKind};
use js_sys::{Object, Reflect, Uint8Array};
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

type MsgCb = StoredValue<Option<Closure<dyn FnMut(web_sys::MessageEvent)>>, LocalStorage>;

fn app_meta(kind: NodeKind) -> (&'static str, &'static str, &'static str) {
    match kind {
        NodeKind::Sheet => ("gridcraft", "Geode Sheets", "&chrome=notitlebar"),
        NodeKind::Slides => ("deckcraft", "Geode Slides", ""),
        _ => ("wordcraft", "Geode Docs", ""),
    }
}

fn post_to_frame(frame: &web_sys::HtmlIFrameElement, obj: &Object) {
    let origin = web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .unwrap_or_else(|| "*".into());
    if let Some(cw) = frame.content_window() {
        let _ = cw.post_message(obj, &origin);
    }
}

fn extract_bytes(data: &JsValue) -> Option<Vec<u8>> {
    let raw = Reflect::get(data, &JsValue::from_str("bytes")).ok()?;
    if raw.is_instance_of::<Uint8Array>() {
        return Some(Uint8Array::new(&raw).to_vec());
    }
    if raw.is_instance_of::<js_sys::ArrayBuffer>() {
        return Some(Uint8Array::new(&raw).to_vec());
    }
    None
}

fn open_bytes_in_frame(frame_ref: NodeRef<leptos::html::Iframe>, app: &'static str, name: String, node_id: String, ctx: AppCtx) {
    spawn_local(async move {
        match get_bytes(&format!("/api/nodes/{node_id}/download")).await {
            Ok(bytes) => {
                if let Some(el) = frame_ref.get_untracked() {
                    let obj = Object::new();
                    let _ = Reflect::set(&obj, &"type".into(), &format!("{app}:open").into());
                    let _ = Reflect::set(&obj, &"name".into(), &name.into());
                    let _ = Reflect::set(&obj, &"bytes".into(), &Uint8Array::from(&bytes[..]).into());
                    post_to_frame(&el, &obj);
                }
            }
            Err(e) => ctx.notify(format!("Failed to load file: {e}")),
        }
    });
}

#[component]
pub fn CraftEditor(node: FileNode, ctx: AppCtx) -> impl IntoView {
    let dialog_ref: NodeRef<leptos::html::Dialog> = NodeRef::new();
    let frame_ref: NodeRef<leptos::html::Iframe> = NodeRef::new();
    let (app, label, extra_q) = app_meta(node.kind);
    let author = ctx.user.get_untracked().map(|u| u.name).unwrap_or_else(|| "Guest".into());
    let my_id = ctx.user.get_untracked().map(|u| u.id).unwrap_or_default();
    let enc_author = js_sys::encode_uri_component(&author).as_string().unwrap_or_default();
    let iframe_src = format!("/apps/{app}/index.html?host=parent&author={enc_author}{extra_q}");

    let status = RwSignal::new("Loading editor...".to_string());
    let dirty = RwSignal::new(false);
    let panel_open = RwSignal::new(false);
    let peers = RwSignal::new(Vec::<CollabPeer>::new());
    let comments = RwSignal::new(Vec::<CommentItem>::new());
    let remote_banner = RwSignal::new(Option::<String>::None);
    let ws_slot: StoredValue<Option<web_sys::WebSocket>, LocalStorage> = StoredValue::new_local(None);
    let ws_cb_slot: MsgCb = StoredValue::new_local(None);
    let win_slot: StoredValue<Option<web_sys::Window>, LocalStorage> = StoredValue::new_local(None);
    let msg_cb_slot: MsgCb = StoredValue::new_local(None);

    Effect::new(move |_| {
        if let Some(d) = dialog_ref.get()
            && !d.open()
        {
            let _ = d.show_modal();
        }
    });

    // Real-time collaboration WebSocket room for this document.
    if let Some(w) = web_sys::window() {
        let loc = w.location();
        let proto = if loc.protocol().unwrap_or_default() == "https:" { "wss" } else { "ws" };
        let host = loc.host().unwrap_or_default();
        let tok = get_token().unwrap_or_default();
        let ws_url = format!("{proto}://{host}/api/ws/doc/{}?token={tok}", node.id);
        if let Ok(ws) = web_sys::WebSocket::new(&ws_url) {
            let my_id_ws = my_id.clone();
            let nid_ws = node.id.clone();
            let name_ws = node.name.clone();
            let on_ws = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |ev: web_sys::MessageEvent| {
                let Some(txt) = ev.data().as_string() else { return; };
                let Ok(msg) = serde_json::from_str::<CollabMsg>(&txt) else { return; };
                match msg {
                    CollabMsg::Presence { peers: list } => peers.set(list),
                    CollabMsg::CommentAdded { comment } => {
                        comments.update(|list| {
                            if !list.iter().any(|c| c.id == comment.id) {
                                list.push(comment);
                            }
                        });
                    }
                    CollabMsg::DocUpdated { author_id, author_name, version_num, .. } => {
                        if author_id != my_id_ws {
                            if dirty.get_untracked() {
                                remote_banner.set(Some(format!("{author_name} saved v{version_num}")));
                            } else {
                                status.set(format!("Synced v{version_num} from {author_name}"));
                                open_bytes_in_frame(frame_ref, app, name_ws.clone(), nid_ws.clone(), ctx);
                            }
                            ctx.trigger_refresh();
                        }
                    }
                    CollabMsg::Editing { .. } => {}
                }
            });
            ws.set_onmessage(Some(on_ws.as_ref().unchecked_ref()));
            ws_slot.set_value(Some(ws));
            ws_cb_slot.set_value(Some(on_ws));
        }
    }

    // postMessage bridge following storytold/craft-libs craft-web-host contract.
    if let Some(w) = web_sys::window() {
        let nid_msg = node.id.clone();
        let name_msg = node.name.clone();
        let my_origin = w.location().origin().unwrap_or_default();
        let on_msg = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |ev: web_sys::MessageEvent| {
            if !my_origin.is_empty() && ev.origin() != my_origin {
                return;
            }
            let data = ev.data();
            let Some(msg_type) = Reflect::get(&data, &JsValue::from_str("type")).ok().and_then(|v| v.as_string()) else {
                return;
            };
            let prefix = format!("{app}:");
            let Some(kind) = msg_type.strip_prefix(&prefix) else { return; };
            match kind {
                "ready" => {
                    status.set("Synced".into());
                    if let Some(el) = frame_ref.get_untracked() {
                        let host_msg = Object::new();
                        let _ = Reflect::set(&host_msg, &"type".into(), &format!("{app}:host").into());
                        let _ = Reflect::set(&host_msg, &"version".into(), &"1".into());
                        let _ = Reflect::set(&host_msg, &"export".into(), &JsValue::TRUE);
                        post_to_frame(&el, &host_msg);
                    }
                    open_bytes_in_frame(frame_ref, app, name_msg.clone(), nid_msg.clone(), ctx);
                }
                "dirty" => {
                    let is_dirty = Reflect::get(&data, &JsValue::from_str("dirty")).ok().and_then(|v| v.as_bool()).unwrap_or(false);
                    dirty.set(is_dirty);
                    status.set(if is_dirty { "Unsaved changes".into() } else { "Synced".into() });
                    ws_slot.with_value(|opt| {
                        if let Some(s) = opt {
                            let _ = s.send_with_str(&format!("{{\"type\":\"editing\",\"active\":{is_dirty}}}"));
                        }
                    });
                }
                "save" => {
                    let Some(bytes) = extract_bytes(&data) else { return; };
                    let save_name = Reflect::get(&data, &JsValue::from_str("name")).ok().and_then(|v| v.as_string()).unwrap_or_else(|| name_msg.clone());
                    let is_export = Reflect::get(&data, &JsValue::from_str("export")).ok().and_then(|v| v.as_bool()).unwrap_or(false);
                    let is_save_as = Reflect::get(&data, &JsValue::from_str("saveAs")).ok().and_then(|v| v.as_bool()).unwrap_or(false);
                    let save_id = Reflect::get(&data, &JsValue::from_str("id")).ok().and_then(|v| v.as_string());
                    let id = nid_msg.clone();
                    status.set("Saving...".into());
                    spawn_local(async move {
                        let res = if is_export || is_save_as {
                            let enc = js_sys::encode_uri_component(&save_name).as_string().unwrap_or(save_name.clone());
                            post_bytes(&format!("/api/nodes/{id}/export-copy?name={enc}"), &bytes).await
                        } else {
                            put_bytes(&format!("/api/nodes/{id}/binary"), &bytes).await
                        };
                        match res {
                            Ok(_) => {
                                if !is_export && !is_save_as {
                                    dirty.set(false);
                                    remote_banner.set(None);
                                    status.set("Saved".into());
                                    ctx.notify("Saved new version");
                                } else {
                                    status.set("Copy saved".into());
                                    ctx.notify(format!("Saved copy: {save_name}"));
                                }
                                if let Some(sid) = save_id
                                    && let Some(el) = frame_ref.get_untracked()
                                {
                                    let ack = Object::new();
                                    let _ = Reflect::set(&ack, &"type".into(), &format!("{app}:saved").into());
                                    let _ = Reflect::set(&ack, &"id".into(), &sid.into());
                                    post_to_frame(&el, &ack);
                                }
                                ctx.reload_files();
                                ctx.trigger_refresh();
                            }
                            Err(e) => {
                                status.set("Save failed".into());
                                ctx.notify(format!("Save failed: {e}"));
                            }
                        }
                    });
                }
                "failed" => {
                    let err_txt = Reflect::get(&data, &JsValue::from_str("error")).ok().and_then(|v| v.as_string()).unwrap_or_else(|| "Editor failed".into());
                    status.set(err_txt.clone());
                    ctx.notify(err_txt);
                }
                _ => {}
            }
        });
        let _ = w.add_event_listener_with_callback("message", on_msg.as_ref().unchecked_ref());
        win_slot.set_value(Some(w));
        msg_cb_slot.set_value(Some(on_msg));
    }

    on_cleanup(move || {
        ws_slot.update_value(|opt| {
            if let Some(s) = opt.take() {
                let _ = s.close();
            }
        });
        ws_cb_slot.set_value(None);
        let win = win_slot.try_update_value(|opt| opt.take()).flatten();
        let cb = msg_cb_slot.try_update_value(|opt| opt.take()).flatten();
        if let (Some(w), Some(c)) = (win, cb) {
            let _ = w.remove_event_listener_with_callback("message", c.as_ref().unchecked_ref());
        }
    });

    let n_share = node.clone();
    let n_reload = node.clone();
    let nid_banner = node.id.clone();
    let name_banner = node.name.clone();
    let close = move || ctx.modal.set(ActiveModal::None);
    let restore_cb = Callback::new(move |()| {
        dirty.set(false);
        remote_banner.set(None);
        open_bytes_in_frame(frame_ref, app, n_reload.name.clone(), n_reload.id.clone(), ctx);
    });

    view! {
        <dialog class="modal modal-editor" node_ref=dialog_ref on:close=move |_| close()>
            <div class="modal-head editor-head">
                <div style="display:flex;align-items:center;gap:10px;min-width:0">
                    <span class="editor-badge">{label}</span>
                    <h3 style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">{node.name.clone()}</h3>
                    <span class="small muted">{move || status.get()}</span>
                </div>
                <div style="display:flex;gap:8px;align-items:center">
                    <div class="collab-bar">
                        <For each=move || peers.get() key=|p| format!("{}-{}", p.user_id, p.editing) let:p>
                            <span class="peer-chip" style:background=p.color title=p.email>{p.name.chars().next().unwrap_or('U').to_ascii_uppercase().to_string()}</span>
                        </For>
                    </div>
                    <button class="btn small" on:click=move |_| panel_open.update(|v| *v = !*v)>
                        {move || format!("Collab ({})", peers.get().len())}
                    </button>
                    <button class="btn small" on:click=move |_| ctx.modal.set(ActiveModal::Share(n_share.clone()))>"Share"</button>
                    <a class="btn small" href=format!("/api/nodes/{}/download", node.id) download=node.name.clone()>"Download"</a>
                    <button class="btn-icon" aria-label="Close editor" on:click=move |_| close()>
                        <SvgIcon path="M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z" size=20/>
                    </button>
                </div>
            </div>
            {move || remote_banner.get().map(|msg| {
                let (nid, nm) = (nid_banner.clone(), name_banner.clone());
                view! {
                    <div class="sync-banner">
                        <span class="small">{format!("{msg}. Reload to see their changes.")}</span>
                        <div style="display:flex;gap:6px">
                            <button class="btn btn-primary small" on:click=move |_| {
                                dirty.set(false);
                                remote_banner.set(None);
                                open_bytes_in_frame(frame_ref, app, nm.clone(), nid.clone(), ctx);
                            }>"Load latest"</button>
                            <button class="btn btn-ghost small" on:click=move |_| remote_banner.set(None)>"Dismiss"</button>
                        </div>
                    </div>
                }
            })}
            <div class="editor-shell">
                <iframe class="craft-frame" node_ref=frame_ref src=iframe_src title=node.name.clone()></iframe>
                {move || panel_open.get().then(|| view! {
                    <CollabPanel node_id=node.id.clone() peers=peers comments=comments on_restore=restore_cb ctx=ctx/>
                })}
            </div>
        </dialog>
    }
}
