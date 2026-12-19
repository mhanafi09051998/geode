use crate::api::{format_ts, patch_json, post_empty, upload_file_chunked};
use crate::components::icons::{KindIcon, SvgIcon};
use crate::state::{ActiveModal, AppCtx};
use geode_shared::{format_bytes, FileNode, NodeKind, StarReq};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn FileList(ctx: AppCtx) -> impl IntoView {
    let dragging = RwSignal::new(false);

    let select_node = move |n: FileNode| {
        ctx.selected.set(Some(n));
        ctx.inspector_open.set(true);
    };

    let open_node = move |n: FileNode| {
        if n.trashed_at.is_some() {
            select_node(n);
            return;
        }
        if n.is_folder {
            ctx.parent_id.set(Some(n.id));
            ctx.selected.set(None);
            ctx.reload_files();
        } else if matches!(n.kind, NodeKind::Doc | NodeKind::Sheet | NodeKind::Slides) {
            ctx.modal.set(ActiveModal::Office(n));
        } else {
            ctx.modal.set(ActiveModal::Preview(n));
        }
    };

    let toggle_star = move |n: FileNode| {
        spawn_local(async move {
            if patch_json::<_, FileNode>(&format!("/api/nodes/{}/star", n.id), &StarReq { starred: !n.starred }).await.is_ok() {
                ctx.reload_files();
            }
        });
    };

    let restore_node = move |id: String| {
        spawn_local(async move {
            if post_empty::<serde_json::Value>(&format!("/api/nodes/{id}/restore")).await.is_ok() {
                ctx.notify("Restored from trash");
                ctx.reload_files();
            }
        });
    };

    let empty_trash = move |_| {
        spawn_local(async move {
            if post_empty::<serde_json::Value>("/api/nodes/trash/empty").await.is_ok() {
                ctx.notify("Trash emptied");
                ctx.reload_files();
            }
        });
    };

    let on_drop = move |ev: web_sys::DragEvent| {
        ev.prevent_default();
        dragging.set(false);
        let Some(dt) = ev.data_transfer() else { return; };
        let Some(files) = dt.files() else { return; };
        let pid = ctx.parent_id.get_untracked();
        let did = ctx.drive_id.get_untracked();
        let mut list = Vec::new();
        for i in 0..files.length() {
            if let Some(f) = files.get(i) { list.push(f); }
        }
        spawn_local(async move {
            for f in list {
                let n = f.name();
                let us = ctx.upload_status;
                us.set(Some(format!("Uploading {n}...")));
                let _ = upload_file_chunked(f, pid.clone(), did.clone(), move |p| {
                    us.set(Some(format!("Uploading {n} ({:.0}%)...", p * 100.0)));
                }).await;
            }
            ctx.upload_status.set(None);
            ctx.notify("Upload complete");
            ctx.reload_files();
        });
    };

    let heading_title = move || match ctx.view.get().as_str() {
        "shared" => "Shared with me",
        "recent" => "Recent",
        "starred" => "Starred",
        "trash" => "Trash",
        "storage" => "Storage",
        _ => "My Drive",
    };

    view! {
        <main
            class="main-card"
            on:dragover=move |ev: web_sys::DragEvent| { ev.prevent_default(); dragging.set(true); }
            on:dragleave=move |_| dragging.set(false)
            on:drop=on_drop
        >
            <div class="drive-header">
                <div class="breadcrumbs">
                    {move || {
                        let crumbs = ctx.breadcrumbs.get();
                        if crumbs.is_empty() {
                            view! { <span>{heading_title()}</span> }.into_any()
                        } else {
                            view! {
                                <For each=move || crumbs.clone() key=|c| c.id.clone().unwrap_or_default() let:c>
                                    <button class="crumb-btn" on:click=move |_| {
                                        ctx.parent_id.set(c.id.clone());
                                        ctx.search_q.set(String::new());
                                        ctx.reload_files();
                                    }>{c.name}</button>
                                </For>
                            }.into_any()
                        }
                    }}
                </div>
                <div class="drive-toolbar">
                    {move || (ctx.view.get() == "trash").then(|| view! {
                        <button class="btn btn-danger" on:click=empty_trash>"Empty trash"</button>
                    })}
                    <button class="btn-icon" title="Sort by name" on:click=move |_| {
                        if ctx.sort_by.get_untracked() == "name" { ctx.sort_desc.update(|v| *v = !*v); } else { ctx.sort_by.set("name".into()); }
                        ctx.reload_files();
                    }>
                        <SvgIcon path="M3 18h6v-2H3v2zM3 6v2h18V6H3zm0 7h12v-2H3v2z" size=18/>
                    </button>
                    <button class="btn-icon" title="Toggle grid/list view" on:click=move |_| ctx.grid_mode.update(|v| *v = !*v)>
                        {move || if ctx.grid_mode.get() {
                            view! { <SvgIcon path="M3 13h2v-2H3v2zm0 4h2v-2H3v2zm0-8h2V7H3v2zm4 4h14v-2H7v2zm0 4h14v-2H7v2zM7 7v2h14V7H7z" size=18/> }
                        } else {
                            view! { <SvgIcon path="M4 11h5V5H4v6zm0 7h5v-6H4v6zm6 0h5v-6h-5v6zm6 0h5v-6h-5v6zm-6-7h5V5h-5v6zm6-6v6h5V5h-5z" size=18/> }
                        }}
                    </button>
                </div>
            </div>

            {move || dragging.get().then(|| view! {
                <div class="drop-banner">"Drop files here to upload into this folder"</div>
            })}

            {move || {
                let list = ctx.items.get();
                if list.is_empty() {
                    return view! {
                        <div class="empty-state">
                            <SvgIcon path="M10 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z" size=44/>
                            <strong>"No files here yet"</strong>
                            <span class="small">"Use New or drag and drop files directly onto this panel."</span>
                        </div>
                    }.into_any();
                }
                if ctx.grid_mode.get() {
                    view! {
                        <div class="drive-grid">
                            <For each=move || ctx.items.get() key=|n| format!("{}-{}", n.id, n.starred) let:n>
                                {
                                    let nc_sel = n.clone();
                                    let nc_open = n.clone();
                                    let nid = n.id.clone();
                                    view! {
                                        <div
                                            class=move || if ctx.selected.get().is_some_and(|s| s.id == nid) { "grid-card selected" } else { "grid-card" }
                                            on:click=move |_| select_node(nc_sel.clone())
                                            on:dblclick=move |_| open_node(nc_open.clone())
                                        >
                                            <div class="grid-thumb">
                                                {if n.kind == NodeKind::Image && n.trashed_at.is_none() {
                                                    view! { <img src=format!("/api/nodes/{}/download?inline=1", n.id) alt=n.name.clone() loading="lazy"/> }.into_any()
                                                } else {
                                                    view! { <KindIcon kind=n.kind/> }.into_any()
                                                }}
                                            </div>
                                            <div class="grid-foot">
                                                <span class="grid-name">{n.name.clone()}</span>
                                                <span class="small muted">{if n.is_folder { "Folder".into() } else { format_bytes(n.size) }}</span>
                                            </div>
                                        </div>
                                    }
                                }
                            </For>
                        </div>
                    }.into_any()
                } else {
                    view! {
                        <div tabindex="0" role="region" aria-label="Files table" class="table-wrapper">
                            <table class="drive-table">
                                <thead>
                                    <tr>
                                        <th>"Name"</th>
                                        <th>"Owner"</th>
                                        <th>"Modified"</th>
                                        <th>"Size"</th>
                                        <th>"Actions"</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    <For each=move || ctx.items.get() key=|n| format!("{}-{}-{}", n.id, n.updated_at, n.starred) let:n>
                                        {
                                            let nid = n.id.clone();
                                            let n_sel = n.clone();
                                            let n_open = n.clone();
                                            let n_open_btn = n.clone();
                                            let n_star = n.clone();
                                            let n_share = n.clone();
                                            let n_ren = n.clone();
                                            let n_mv = n.clone();
                                            let n_tr = n.clone();
                                            let n_pg = n.clone();
                                            let restore_id = n.id.clone();
                                            let in_trash = n.trashed_at.is_some();
                                            view! {
                                                <tr
                                                    class=move || if ctx.selected.get().is_some_and(|s| s.id == nid) { "selected" } else { "" }
                                                    on:click=move |_| select_node(n_sel.clone())
                                                    on:dblclick=move |_| open_node(n_open.clone())
                                                >
                                                    <td data-label="Name">
                                                        <div class="name-cell">
                                                            <KindIcon kind=n.kind/>
                                                            <button class="name-btn" on:click=move |ev| {
                                                                ev.stop_propagation();
                                                                if n_open_btn.is_folder {
                                                                    open_node(n_open_btn.clone());
                                                                } else {
                                                                    select_node(n_open_btn.clone());
                                                                }
                                                            }>{n.name.clone()}</button>
                                                        </div>
                                                    </td>
                                                    <td data-label="Owner" class="muted">{n.owner_name.clone()}</td>
                                                    <td data-label="Modified" class="muted">{format_ts(n.updated_at)}</td>
                                                    <td data-label="Size" class="muted">{if n.is_folder { "-".into() } else { format_bytes(n.size) }}</td>
                                                    <td data-label="Actions">
                                                        <div class="row-actions" on:click=move |ev| ev.stop_propagation()>
                                                            {if in_trash {
                                                                view! {
                                                                    <button class="btn btn-ghost small" on:click=move |_| restore_node(restore_id.clone())>"Restore"</button>
                                                                    <button class="btn btn-danger small" on:click=move |_| ctx.modal.set(ActiveModal::PurgeConfirm(n_pg.clone()))>"Delete"</button>
                                                                }.into_any()
                                                            } else {
                                                                view! {
                                                                    <button class="btn-icon" title=if n.starred { "Unstar" } else { "Star" } on:click=move |_| toggle_star(n_star.clone())>
                                                                        <SvgIcon path=if n.starred { "M12 17.27L18.18 21l-1.64-7.03L22 9.24l-7.19-.61L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21z" } else { "M22 9.24l-7.19-.62L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21 12 17.27 18.18 21l-1.63-7.03L22 9.24zM12 15.4l-3.76 2.27 1-4.28-3.32-2.88 4.38-.38L12 6.1l1.71 4.04 4.38.38-3.32 2.88 1 4.28L12 15.4z" } size=17/>
                                                                    </button>
                                                                    <button class="btn-icon" title="Share" on:click=move |_| ctx.modal.set(ActiveModal::Share(n_share.clone()))>
                                                                        <SvgIcon path="M18 16.08c-.76 0-1.44.3-1.96.77L8.91 12.7c.05-.23.09-.46.09-.7s-.04-.47-.09-.7l7.05-4.11c.54.5 1.25.81 2.04.81a3 3 0 1 0-3-3c0 .24.04.47.09.7L8.04 9.81a3 3 0 1 0 0 4.38l7.12 4.16c-.05.21-.08.43-.08.65a3 3 0 1 0 3-2.92z" size=17/>
                                                                    </button>
                                                                    <a class="btn-icon" title="Download" href=format!("/api/nodes/{}/download", n.id) download=n.name.clone()>
                                                                        <SvgIcon path="M5 20h14v-2H5v2zM19 9h-4V3H9v6H5l7 7 7-7z" size=17/>
                                                                    </a>
                                                                    <button class="btn-icon" title="Rename" on:click=move |_| ctx.modal.set(ActiveModal::Rename(n_ren.clone()))>
                                                                        <SvgIcon path="M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25zM20.71 7.04a1 1 0 0 0 0-1.41l-2.34-2.34a1 1 0 0 0-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83z" size=17/>
                                                                    </button>
                                                                    <button class="btn-icon" title="Move" on:click=move |_| ctx.modal.set(ActiveModal::Move(n_mv.clone()))>
                                                                        <SvgIcon path="M20 6h-8l-2-2H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2zm-6 12v-3h-4v-4h4V8l5 5-5 5z" size=17/>
                                                                    </button>
                                                                    <button class="btn-icon" title="Move to trash" on:click=move |_| ctx.modal.set(ActiveModal::TrashConfirm(n_tr.clone()))>
                                                                        <SvgIcon path="M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z" size=17/>
                                                                    </button>
                                                                }.into_any()
                                                            }}
                                                        </div>
                                                    </td>
                                                </tr>
                                            }
                                        }
                                    </For>
                                </tbody>
                            </table>
                        </div>
                    }.into_any()
                }
            }}
        </main>
    }
}
