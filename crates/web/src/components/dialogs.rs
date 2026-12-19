use crate::api::{delete_json, get_json, patch_json, post_empty, post_json};
use crate::state::{ActiveModal, AppCtx};
use geode_shared::{
    format_bytes, CreateFolderReq, CreateSharedDriveReq, FileNode, MoveReq, RenameReq,
    SharedDrive, UpdateQuotaReq, UserInfo, WebdavPasswordResp,
};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn SimpleModal(
    title: String,
    ctx: AppCtx,
    children: Children,
) -> impl IntoView {
    let dialog_ref: NodeRef<leptos::html::Dialog> = NodeRef::new();
    Effect::new(move |_| {
        if let Some(d) = dialog_ref.get()
            && !d.open() { let _ = d.show_modal(); }
    });
    let close = move || ctx.modal.set(ActiveModal::None);
    view! {
        <dialog
            class="modal"
            node_ref=dialog_ref
            on:close=move |_| close()
            on:click=move |ev: web_sys::MouseEvent| {
                if let Some(d) = dialog_ref.get()
                    && ev.target() == Some(d.into()) { close(); }
            }
        >
            <div class="modal-head">
                <h3>{title}</h3>
                <button class="btn-icon" aria-label="Close dialog" on:click=move |_| close()>"×"</button>
            </div>
            {children()}
        </dialog>
    }
}

#[component]
pub fn NewFolderModal(ctx: AppCtx) -> impl IntoView {
    let name = RwSignal::new(String::new());
    let submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let n = name.get_untracked().trim().to_string();
        if n.is_empty() { return; }
        let req = CreateFolderReq {
            name: n,
            parent_id: ctx.parent_id.get_untracked(),
            drive_id: ctx.drive_id.get_untracked(),
            color: None,
        };
        spawn_local(async move {
            match post_json::<_, FileNode>("/api/nodes/folder", &req).await {
                Ok(_) => { ctx.modal.set(ActiveModal::None); ctx.reload_files(); }
                Err(e) => ctx.notify(e),
            }
        });
    };
    view! {
        <SimpleModal title="New folder".into() ctx=ctx>
            <form on:submit=submit>
                <div class="modal-body">
                    <input class="input" required placeholder="Untitled folder" autofocus prop:value=move || name.get() on:input=move |ev| name.set(event_target_value(&ev))/>
                </div>
                <div class="modal-foot">
                    <button class="btn" type="button" on:click=move |_| ctx.modal.set(ActiveModal::None)>"Cancel"</button>
                    <button class="btn btn-primary" type="submit">"Create"</button>
                </div>
            </form>
        </SimpleModal>
    }
}

#[component]
pub fn NewDriveModal(ctx: AppCtx) -> impl IntoView {
    let name = RwSignal::new(String::new());
    let submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let n = name.get_untracked().trim().to_string();
        if n.is_empty() { return; }
        spawn_local(async move {
            match post_json::<_, SharedDrive>("/api/drives", &CreateSharedDriveReq { name: n, color: None }).await {
                Ok(_) => { ctx.modal.set(ActiveModal::None); ctx.reload_drives(); ctx.notify("Shared Drive created"); }
                Err(e) => ctx.notify(e),
            }
        });
    };
    view! {
        <SimpleModal title="New Shared Drive".into() ctx=ctx>
            <form on:submit=submit>
                <div class="modal-body">
                    <input class="input" required placeholder="Team name" autofocus prop:value=move || name.get() on:input=move |ev| name.set(event_target_value(&ev))/>
                </div>
                <div class="modal-foot">
                    <button class="btn" type="button" on:click=move |_| ctx.modal.set(ActiveModal::None)>"Cancel"</button>
                    <button class="btn btn-primary" type="submit">"Create"</button>
                </div>
            </form>
        </SimpleModal>
    }
}

#[component]
pub fn RenameModal(node: FileNode, ctx: AppCtx) -> impl IntoView {
    let name = RwSignal::new(node.name.clone());
    let id = node.id.clone();
    let submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let n = name.get_untracked().trim().to_string();
        let nid = id.clone();
        spawn_local(async move {
            match patch_json::<_, FileNode>(&format!("/api/nodes/{nid}/rename"), &RenameReq { name: n }).await {
                Ok(_) => { ctx.modal.set(ActiveModal::None); ctx.reload_files(); }
                Err(e) => ctx.notify(e),
            }
        });
    };
    view! {
        <SimpleModal title="Rename".into() ctx=ctx>
            <form on:submit=submit>
                <div class="modal-body">
                    <input class="input" required autofocus prop:value=move || name.get() on:input=move |ev| name.set(event_target_value(&ev))/>
                </div>
                <div class="modal-foot">
                    <button class="btn" type="button" on:click=move |_| ctx.modal.set(ActiveModal::None)>"Cancel"</button>
                    <button class="btn btn-primary" type="submit">"Save"</button>
                </div>
            </form>
        </SimpleModal>
    }
}

#[component]
pub fn MoveModal(node: FileNode, ctx: AppCtx) -> impl IntoView {
    let id = node.id.clone();
    let folders = move || ctx.items.get().into_iter().filter(|n| n.is_folder && n.id != id).collect::<Vec<_>>();
    let target = RwSignal::new(String::new());
    let mv_id = node.id.clone();
    let submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let dest = target.get_untracked();
        let pid = if dest.is_empty() { None } else { Some(dest) };
        let nid = mv_id.clone();
        spawn_local(async move {
            match patch_json::<_, FileNode>(&format!("/api/nodes/{nid}/move"), &MoveReq { parent_id: pid, drive_id: None }).await {
                Ok(_) => { ctx.modal.set(ActiveModal::None); ctx.reload_files(); ctx.notify("Moved"); }
                Err(e) => ctx.notify(e),
            }
        });
    };
    view! {
        <SimpleModal title=format!("Move {}", node.name) ctx=ctx>
            <form on:submit=submit>
                <div class="modal-body">
                    <select class="input" prop:value=move || target.get() on:change=move |ev| target.set(event_target_value(&ev))>
                        <option value="">"My Drive (root)"</option>
                        <For each=folders key=|f| f.id.clone() let:f>
                            <option value=f.id>{f.name}</option>
                        </For>
                    </select>
                </div>
                <div class="modal-foot">
                    <button class="btn" type="button" on:click=move |_| ctx.modal.set(ActiveModal::None)>"Cancel"</button>
                    <button class="btn btn-primary" type="submit">"Move here"</button>
                </div>
            </form>
        </SimpleModal>
    }
}

#[component]
pub fn ConfirmDeleteModal(node: FileNode, permanent: bool, ctx: AppCtx) -> impl IntoView {
    let id = node.id.clone();
    let act = move |_| {
        let nid = id.clone();
        spawn_local(async move {
            let res = if permanent {
                delete_json::<serde_json::Value>(&format!("/api/nodes/{nid}")).await
            } else {
                post_empty::<serde_json::Value>(&format!("/api/nodes/{nid}/trash")).await
            };
            match res {
                Ok(_) => {
                    ctx.modal.set(ActiveModal::None);
                    ctx.selected.set(None);
                    ctx.reload_files();
                    ctx.notify(if permanent { "Deleted permanently" } else { "Moved to trash" });
                }
                Err(e) => ctx.notify(e),
            }
        });
    };
    let title = if permanent { "Delete permanently?" } else { "Move to trash?" };
    let msg = if permanent {
        format!("\"{}\" will be permanently removed and cannot be recovered.", node.name)
    } else {
        format!("\"{}\" will be moved to Trash where you can restore it later.", node.name)
    };
    view! {
        <SimpleModal title=title.into() ctx=ctx>
            <div class="modal-body"><p style="margin:0">{msg}</p></div>
            <div class="modal-foot">
                <button class="btn" autofocus on:click=move |_| ctx.modal.set(ActiveModal::None)>"Cancel"</button>
                <button class="btn btn-danger" on:click=act>{if permanent { "Delete forever" } else { "Move to trash" }}</button>
            </div>
        </SimpleModal>
    }
}

#[component]
pub fn WebdavModal(ctx: AppCtx) -> impl IntoView {
    let creds = RwSignal::new(Option::<WebdavPasswordResp>::None);
    let generate = move |_| {
        spawn_local(async move {
            match post_empty::<WebdavPasswordResp>("/api/auth/webdav-password").await {
                Ok(c) => creds.set(Some(c)),
                Err(e) => ctx.notify(e),
            }
        });
    };
    view! {
        <SimpleModal title="WebDAV App Password".into() ctx=ctx>
            <div class="modal-body">
                <p class="small muted" style="margin:0">
                    "Because Geode uses passwordless email sign-in, generate an app password below to mount your drive in Windows Explorer, macOS Finder, or rclone."
                </p>
                <code class="deploy-cmd mono">{move || ctx.cfg.get().map(|c| format!("{}/webdav/", c.public_url)).unwrap_or_else(|| "/webdav/".into())}</code>
                {move || creds.get().map(|c| view! {
                    <div class="otp-alert mono">
                        <div>{"User: "}{c.email}</div>
                        <div>{"Pass: "}{c.password}</div>
                    </div>
                })}
                <button class="btn btn-primary" on:click=generate>"Generate new app password"</button>
            </div>
        </SimpleModal>
    }
}

#[component]
pub fn AdminModal(ctx: AppCtx) -> impl IntoView {
    let users = RwSignal::new(Vec::<UserInfo>::new());
    let load = move || {
        spawn_local(async move {
            if let Ok(list) = get_json::<Vec<UserInfo>>("/api/admin/users").await { users.set(list); }
        });
    };
    load();
    view! {
        <SimpleModal title="Admin: Users & Quotas".into() ctx=ctx>
            <div class="modal-body">
                <For each=move || users.get() key=|u| u.id.clone() let:u>
                    {
                        let uid = u.id.clone();
                        let cur_gb = (u.quota_bytes / (1024 * 1024 * 1024)).max(1);
                        view! {
                            <div class="list-row">
                                <div>
                                    <div class="small"><strong>{u.name}</strong>{if u.is_admin { " (admin)" } else { "" }}</div>
                                    <div class="small muted">{format!("{} | {} used", u.email, format_bytes(u.used_bytes))}</div>
                                </div>
                                <button class="btn small" on:click=move |_| {
                                    let id = uid.clone();
                                    let next_bytes = (cur_gb + 10) * 1024 * 1024 * 1024;
                                    spawn_local(async move {
                                        let _ = patch_json::<_, serde_json::Value>(&format!("/api/admin/users/{id}"), &UpdateQuotaReq { quota_bytes: next_bytes, is_admin: None }).await;
                                        load();
                                    });
                                }>{format!("{cur_gb} GB (+10)")}</button>
                            </div>
                        }
                    }
                </For>
            </div>
        </SimpleModal>
    }
}
