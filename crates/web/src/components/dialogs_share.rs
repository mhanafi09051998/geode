use crate::api::{copy_to_clipboard, delete_json, get_json, post_json};
use crate::components::dialogs::SimpleModal;
use crate::state::AppCtx;
use geode_shared::{
    CreateLinkReq, FileNode, NodeDetailResp, PublicLink, Role, ShareGrant, ShareUserReq,
};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn ShareModal(node: FileNode, ctx: AppCtx) -> impl IntoView {
    let shares = RwSignal::new(Vec::<ShareGrant>::new());
    let links = RwSignal::new(Vec::<PublicLink>::new());
    let email = RwSignal::new(String::new());
    let role = RwSignal::new("viewer".to_string());
    let link_pw = RwSignal::new(String::new());
    let link_hours = RwSignal::new("0".to_string());
    let allow_dl = RwSignal::new(true);

    let nid_load = node.id.clone();
    let reload = move || {
        let id = nid_load.clone();
        spawn_local(async move {
            if let Ok(d) = get_json::<NodeDetailResp>(&format!("/api/nodes/{id}")).await {
                shares.set(d.shares);
                links.set(d.links);
            }
        });
    };
    reload();

    let nid_add = node.id.clone();
    let add_user = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let em = email.get_untracked().trim().to_string();
        if em.is_empty() { return; }
        let r = Role::parse(&role.get_untracked());
        let id = nid_add.clone();
        spawn_local(async move {
            match post_json::<_, Vec<ShareGrant>>(&format!("/api/nodes/{id}/shares"), &ShareUserReq { email: em, role: r }).await {
                Ok(list) => { shares.set(list); email.set(String::new()); ctx.notify("Access granted"); }
                Err(e) => ctx.notify(e),
            }
        });
    };

    let nid_link = node.id.clone();
    let make_link = move |_| {
        let pw = link_pw.get_untracked();
        let hrs: u64 = link_hours.get_untracked().parse().unwrap_or(0);
        let req = CreateLinkReq {
            role: Role::Viewer,
            password: (!pw.trim().is_empty()).then_some(pw),
            allow_download: allow_dl.get_untracked(),
            expires_hours: (hrs > 0).then_some(hrs),
        };
        let id = nid_link.clone();
        spawn_local(async move {
            match post_json::<_, PublicLink>(&format!("/api/nodes/{id}/links"), &req).await {
                Ok(l) => {
                    links.update(|ls| ls.insert(0, l));
                    link_pw.set(String::new());
                    ctx.notify("Public link created");
                }
                Err(e) => ctx.notify(e),
            }
        });
    };

    view! {
        <SimpleModal title=format!("Share \"{}\"", node.name) ctx=ctx>
            <div class="modal-body">
                <form on:submit=add_user style="display:flex;gap:8px;flex-wrap:wrap">
                    <input class="input" style="flex:1;min-width:180px" type="email" required placeholder="Add people by email" prop:value=move || email.get() on:input=move |ev| email.set(event_target_value(&ev))/>
                    <select class="input" style="width:120px" prop:value=move || role.get() on:change=move |ev| role.set(event_target_value(&ev))>
                        <option value="viewer">"Viewer"</option>
                        <option value="commenter">"Commenter"</option>
                        <option value="editor">"Editor"</option>
                    </select>
                    <button class="btn btn-primary" type="submit">"Share"</button>
                </form>

                <For each=move || shares.get() key=|s| s.id.clone() let:s>
                    {
                        let nid = s.node_id.clone();
                        let uid = s.user_id.clone();
                        view! {
                            <div class="list-row">
                                <div>
                                    <div class="small"><strong>{s.name}</strong>{" - "}{s.role.as_str()}</div>
                                    <div class="small muted">{s.email}</div>
                                </div>
                                <button class="btn btn-ghost small" on:click=move |_| {
                                    let (a, b) = (nid.clone(), uid.clone());
                                    spawn_local(async move {
                                        if let Ok(list) = delete_json::<Vec<ShareGrant>>(&format!("/api/nodes/{a}/shares/{b}")).await { shares.set(list); }
                                    });
                                }>"Remove"</button>
                            </div>
                        }
                    }
                </For>

                <div class="menu-sep"></div>
                <strong class="small">"Public link"</strong>
                <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center">
                    <input class="input" style="flex:1;min-width:140px" type="password" placeholder="Optional password" prop:value=move || link_pw.get() on:input=move |ev| link_pw.set(event_target_value(&ev))/>
                    <select class="input" style="width:130px" prop:value=move || link_hours.get() on:change=move |ev| link_hours.set(event_target_value(&ev))>
                        <option value="0">"Never expires"</option>
                        <option value="24">"24 hours"</option>
                        <option value="168">"7 days"</option>
                        <option value="720">"30 days"</option>
                    </select>
                    <label class="small" style="display:flex;gap:4px;align-items:center">
                        <input type="checkbox" prop:checked=move || allow_dl.get() on:change=move |ev| allow_dl.set(event_target_checked(&ev))/>
                        "Allow download"
                    </label>
                    <button class="btn" on:click=make_link>"Create link"</button>
                </div>

                <For each=move || links.get() key=|l| l.token.clone() let:l>
                    {
                        let tok = l.token.clone();
                        let tok_del = l.token.clone();
                        let nid = l.node_id.clone();
                        let full_url = format!(
                            "{}/s/{}",
                            web_sys::window().and_then(|w| w.location().origin().ok()).unwrap_or_default(),
                            tok
                        );
                        let copy_url = full_url.clone();
                        view! {
                            <div class="list-row">
                                <span class="small mono" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">{full_url}</span>
                                <div style="display:flex;gap:4px">
                                    <button class="btn small" on:click=move |_| { copy_to_clipboard(&copy_url); ctx.notify("Link copied"); }>"Copy"</button>
                                    <button class="btn btn-danger small" on:click=move |_| {
                                        let (a, b) = (nid.clone(), tok_del.clone());
                                        spawn_local(async move {
                                            if delete_json::<serde_json::Value>(&format!("/api/nodes/{a}/links/{b}")).await.is_ok() {
                                                links.update(|ls| ls.retain(|x| x.token != b));
                                            }
                                        });
                                    }>"Revoke"</button>
                                </div>
                            </div>
                        }
                    }
                </For>
            </div>
        </SimpleModal>
    }
}
