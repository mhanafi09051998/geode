use crate::api::{post_json, upload_file_chunked};
use crate::components::icons::SvgIcon;
use crate::state::{ActiveModal, AppCtx};
use geode_shared::{format_bytes, CreateOfficeReq, OfficeDocResp};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn Sidebar(ctx: AppCtx) -> impl IntoView {
    let menu_open = RwSignal::new(false);
    let file_input_ref: NodeRef<leptos::html::Input> = NodeRef::new();

    let go = move |v: &'static str| {
        ctx.search_q.set(String::new());
        ctx.view.set(v.into());
        ctx.parent_id.set(None);
        ctx.drive_id.set(None);
        ctx.selected.set(None);
        ctx.reload_files();
    };

    let open_drive = move |id: String| {
        ctx.search_q.set(String::new());
        ctx.view.set("drive".into());
        ctx.parent_id.set(None);
        ctx.drive_id.set(Some(id));
        ctx.selected.set(None);
        ctx.reload_files();
    };

    let create_office = move |kind: &'static str, title: &'static str| {
        menu_open.set(false);
        let pid = ctx.parent_id.get_untracked();
        let did = ctx.drive_id.get_untracked();
        spawn_local(async move {
            let req = CreateOfficeReq { name: title.into(), kind: kind.into(), parent_id: pid, drive_id: did };
            match post_json::<_, OfficeDocResp>("/api/nodes/office", &req).await {
                Ok(resp) => {
                    ctx.reload_files();
                    ctx.modal.set(ActiveModal::Office(resp.node));
                }
                Err(e) => ctx.notify(e),
            }
        });
    };

    let on_file_picked = move |_| {
        let Some(input) = file_input_ref.get() else { return; };
        let Some(files) = input.files() else { return; };
        let pid = ctx.parent_id.get_untracked();
        let did = ctx.drive_id.get_untracked();
        let mut list = Vec::new();
        for i in 0..files.length() {
            if let Some(f) = files.get(i) { list.push(f); }
        }
        input.set_value("");
        if list.is_empty() { return; }
        spawn_local(async move {
            for f in list {
                let name = f.name();
                ctx.upload_status.set(Some(format!("Uploading {name} (0%)...")));
                let us = ctx.upload_status;
                let n_clone = name.clone();
                let res = upload_file_chunked(f, pid.clone(), did.clone(), move |p| {
                    us.set(Some(format!("Uploading {n_clone} ({:.0}%)...", p * 100.0)));
                }).await;
                if let Err(e) = res {
                    ctx.notify(format!("Upload failed: {e}"));
                }
            }
            ctx.upload_status.set(None);
            ctx.notify("Upload complete");
            ctx.reload_files();
        });
    };

    let is_active = move |name: &'static str| ctx.view.get() == name && ctx.drive_id.get().is_none();

    view! {
        <aside class="sidebar">
            <input type="file" multiple class="sr-only" node_ref=file_input_ref on:change=on_file_picked/>
            <div class="new-btn-wrap">
                <button class="new-btn" on:click=move |_| menu_open.update(|v| *v = !*v)>
                    <SvgIcon path="M19 13h-6v6h-2v-6H5v-2h6V5h2v6h6v2z" size=22/>
                    <span>"New"</span>
                </button>
                {move || menu_open.get().then(|| view! {
                    <div class="dropdown-menu" role="menu">
                        <button class="menu-item" on:click=move |_| { menu_open.set(false); ctx.modal.set(ActiveModal::NewFolder); }>"New folder"</button>
                        <button class="menu-item" on:click=move |_| {
                            menu_open.set(false);
                            if let Some(el) = file_input_ref.get() {
                                el.unchecked_ref::<web_sys::HtmlElement>().click();
                            }
                        }>"File upload"</button>
                        <div class="menu-sep"></div>
                        <button class="menu-item" on:click=move |_| create_office("doc", "Untitled document")>"Geode Docs"</button>
                        <button class="menu-item" on:click=move |_| create_office("sheet", "Untitled spreadsheet")>"Geode Sheets"</button>
                        <button class="menu-item" on:click=move |_| create_office("slides", "Untitled presentation")>"Geode Slides"</button>
                        <div class="menu-sep"></div>
                        <button class="menu-item" on:click=move |_| { menu_open.set(false); ctx.modal.set(ActiveModal::NewDrive); }>"New Shared Drive"</button>
                    </div>
                })}
            </div>

            <button class=move || if is_active("mydrive") { "nav-item active" } else { "nav-item" } on:click=move |_| go("mydrive")>
                <SvgIcon path="M10 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z" size=18/>
                <span>"My Drive"</span>
            </button>
            <For each=move || ctx.drives.get() key=|d| d.id.clone() let:d>
                {
                    let did = d.id.clone();
                    let did_click = d.id.clone();
                    view! {
                        <button
                            class=move || if ctx.drive_id.get().as_deref() == Some(did.as_str()) { "nav-item active" } else { "nav-item" }
                            on:click=move |_| open_drive(did_click.clone())
                        >
                            <SvgIcon path="M16 11c1.66 0 2.99-1.34 2.99-3S17.66 5 16 5c-1.66 0-3 1.34-3 3s1.34 3 3 3zm-8 0c1.66 0 2.99-1.34 2.99-3S9.66 5 8 5C6.34 5 5 6.34 5 8s1.34 3 3 3zm0 2c-2.33 0-7 1.17-7 3.5V19h14v-2.5c0-2.33-4.67-3.5-7-3.5z" size=18/>
                            <span>{d.name}</span>
                        </button>
                    }
                }
            </For>
            <button class=move || if is_active("shared") { "nav-item active" } else { "nav-item" } on:click=move |_| go("shared")>
                <SvgIcon path="M16 11c1.66 0 3-1.34 3-3s-1.34-3-3-3-3 1.34-3 3 1.34 3 3 3zm-8 0c1.66 0 3-1.34 3-3S9.66 5 8 5 5 6.34 5 8s1.34 3 3 3zm0 2c-2.33 0-7 1.17-7 3.5V19h14v-2.5c0-2.33-4.67-3.5-7-3.5z" size=18/>
                <span>"Shared with me"</span>
            </button>
            <button class=move || if is_active("recent") { "nav-item active" } else { "nav-item" } on:click=move |_| go("recent")>
                <SvgIcon path="M11.99 2C6.47 2 2 6.48 2 12s4.47 10 9.99 10C17.52 22 22 17.52 22 12S17.52 2 11.99 2zM12 20c-4.42 0-8-3.58-8-8s3.58-8 8-8 8 3.58 8 8-3.58 8-8 8zm.5-13H11v6l5.25 3.15.75-1.23-4.5-2.67z" size=18/>
                <span>"Recent"</span>
            </button>
            <button class=move || if is_active("starred") { "nav-item active" } else { "nav-item" } on:click=move |_| go("starred")>
                <SvgIcon path="M12 17.27L18.18 21l-1.64-7.03L22 9.24l-7.19-.61L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21z" size=18/>
                <span>"Starred"</span>
            </button>
            <button class=move || if is_active("trash") { "nav-item active" } else { "nav-item" } on:click=move |_| go("trash")>
                <SvgIcon path="M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z" size=18/>
                <span>"Trash"</span>
            </button>
            <button class=move || if is_active("storage") { "nav-item active" } else { "nav-item" } on:click=move |_| go("storage")>
                <SvgIcon path="M19.35 10.04A7.49 7.49 0 0 0 12 4C9.11 4 6.6 5.64 5.35 8.04A5.994 5.994 0 0 0 0 14c0 3.31 2.69 6 6 6h13c2.76 0 5-2.24 5-5 0-2.64-2.05-4.78-4.65-4.96z" size=18/>
                <span>"Storage"</span>
            </button>
            {move || ctx.user.get().is_some_and(|u| u.is_admin).then(|| view! {
                <button class="nav-item" on:click=move |_| ctx.modal.set(ActiveModal::Admin)>
                    <SvgIcon path="M12 1L3 5v6c0 5.55 3.84 10.74 9 12 5.16-1.26 9-6.45 9-12V5l-9-4z" size=18/>
                    <span>"Admin"</span>
                </button>
            })}

            <div class="quota-box">
                {move || {
                    let q = ctx.quota.get();
                    let pct = if q.quota_bytes == 0 { 0.0 } else { ((q.used_bytes as f64 / q.quota_bytes as f64) * 100.0).min(100.0) };
                    let w = format!("{pct:.1}%");
                    view! {
                        <div class="quota-track"><div class="quota-fill" style:width=w></div></div>
                        <div class="small muted">{format!("{} of {} used", format_bytes(q.used_bytes), format_bytes(q.quota_bytes))}</div>
                    }
                }}
            </div>
        </aside>
    }
}
