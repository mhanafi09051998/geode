use crate::api::{format_ts, get_json, post_empty, post_json};
use crate::components::icons::{KindIcon, SvgIcon};
use crate::state::{ActiveModal, AppCtx};
use geode_shared::{format_bytes, ActivityItem, CommentItem, CommentReq, FileVersion, NodeKind};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn Inspector(ctx: AppCtx) -> impl IntoView {
    let tab = RwSignal::new(0u8); // 0=details, 1=comments, 2=versions, 3=activity
    let comments = RwSignal::new(Vec::<CommentItem>::new());
    let versions = RwSignal::new(Vec::<FileVersion>::new());
    let activity = RwSignal::new(Vec::<ActivityItem>::new());
    let new_comment = RwSignal::new(String::new());

    Effect::new(move |_| {
        let sel = ctx.selected.get();
        let _ = ctx.refresh_tick.get();
        let Some(node) = sel else {
            comments.set(vec![]);
            versions.set(vec![]);
            activity.set(vec![]);
            return;
        };
        let id = node.id;
        spawn_local(async move {
            if let Ok(c) = get_json::<Vec<CommentItem>>(&format!("/api/nodes/{id}/comments")).await { comments.set(c); }
            if let Ok(v) = get_json::<Vec<FileVersion>>(&format!("/api/nodes/{id}/versions")).await { versions.set(v); }
            if let Ok(a) = get_json::<Vec<ActivityItem>>(&format!("/api/nodes/{id}/activity")).await { activity.set(a); }
        });
    });

    let add_comment = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let Some(node) = ctx.selected.get_untracked() else { return; };
        let body = new_comment.get_untracked().trim().to_string();
        if body.is_empty() { return; }
        spawn_local(async move {
            if post_json::<_, CommentItem>(&format!("/api/nodes/{}/comments", node.id), &CommentReq { body }).await.is_ok() {
                new_comment.set(String::new());
                ctx.trigger_refresh();
            }
        });
    };

    view! {
        <aside class="inspector">
            <div class="inspector-head">
                <strong>{move || ctx.selected.get().map(|n| n.name).unwrap_or_else(|| "Details".into())}</strong>
                <button class="btn-icon" aria-label="Close details" on:click=move |_| ctx.inspector_open.set(false)>
                    <SvgIcon path="M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z" size=18/>
                </button>
            </div>
            <div class="inspector-tabs">
                <button class=move || if tab.get() == 0 { "tab-btn active" } else { "tab-btn" } on:click=move |_| tab.set(0)>"Info"</button>
                <button class=move || if tab.get() == 1 { "tab-btn active" } else { "tab-btn" } on:click=move |_| tab.set(1)>"Notes"</button>
                <button class=move || if tab.get() == 2 { "tab-btn active" } else { "tab-btn" } on:click=move |_| tab.set(2)>"Vers"</button>
                <button class=move || if tab.get() == 3 { "tab-btn active" } else { "tab-btn" } on:click=move |_| tab.set(3)>"Log"</button>
            </div>
            <div class="inspector-body">
                {move || match ctx.selected.get() {
                    None => view! { <p class="muted small">"Select a file or folder to view details, comments, version history, and activity."</p> }.into_any(),
                    Some(n) => match tab.get() {
                        0 => {
                            let n_open = n.clone();
                            let n_share = n.clone();
                            let open_label = if n.is_folder {
                                "Open folder"
                            } else if matches!(n.kind, NodeKind::Doc | NodeKind::Sheet | NodeKind::Slides) {
                                "Open / Edit"
                            } else {
                                "Preview"
                            };
                            let in_trash = n.trashed_at.is_some();
                            let dl_href = format!("/api/nodes/{}/download", n.id);
                            let dl_name = n.name.clone();
                            view! {
                                <div style="display:flex;align-items:center;gap:10px">
                                    <KindIcon kind=n.kind/>
                                    <span class="small"><strong>{n.kind.label()}</strong></span>
                                </div>
                                {(!in_trash).then(|| view! {
                                    <div style="display:flex;flex-wrap:wrap;gap:6px;margin:4px 0">
                                        <button class="btn btn-primary small" on:click=move |_| {
                                            let cur = n_open.clone();
                                            if cur.is_folder {
                                                ctx.parent_id.set(Some(cur.id));
                                                ctx.selected.set(None);
                                                ctx.reload_files();
                                            } else if matches!(cur.kind, NodeKind::Doc | NodeKind::Sheet | NodeKind::Slides) {
                                                ctx.modal.set(ActiveModal::Office(cur));
                                            } else {
                                                ctx.modal.set(ActiveModal::Preview(cur));
                                            }
                                        }>{open_label}</button>
                                        <button class="btn small" on:click=move |_| ctx.modal.set(ActiveModal::Share(n_share.clone()))>"Share"</button>
                                        {(!n.is_folder).then(|| view! {
                                            <a class="btn small" href=dl_href download=dl_name>"Download"</a>
                                        })}
                                    </div>
                                })}
                                <div class="small"><strong>"Owner: "</strong>{n.owner_name}</div>
                                <div class="small"><strong>"Size: "</strong>{format_bytes(n.size)}</div>
                                <div class="small"><strong>"Updated: "</strong>{format_ts(n.updated_at)}</div>
                                <div class="small"><strong>"Access: "</strong>{n.role.as_str()}</div>
                                <div class="small mono muted" style="word-break:break-all">{n.mime}</div>
                                {n.sha256.as_ref().map(|h| {
                                    let short = h.chars().take(16).collect::<String>();
                                    view! { <div class="small mono muted">{format!("SHA-256: {short}...")}</div> }
                                })}
                            }.into_any()
                        },
                        1 => view! {
                            <form on:submit=add_comment style="display:flex;gap:6px">
                                <input class="input" placeholder="Add comment..." prop:value=move || new_comment.get() on:input=move |ev| new_comment.set(event_target_value(&ev))/>
                                <button class="btn btn-primary" type="submit">"Post"</button>
                            </form>
                            <For each=move || comments.get() key=|c| c.id.clone() let:c>
                                {
                                    let nid = c.node_id.clone();
                                    let cid = c.id.clone();
                                    view! {
                                        <div class="list-row" style="flex-direction:column;align-items:stretch">
                                            <div style="display:flex;justify-content:space-between">
                                                <strong class="small">{c.author_name}</strong>
                                                <button class="btn btn-ghost small" style="height:24px;padding:0 8px" on:click=move |_| {
                                                    let (a, b) = (nid.clone(), cid.clone());
                                                    spawn_local(async move {
                                                        let _ = post_empty::<serde_json::Value>(&format!("/api/nodes/{a}/comments/{b}/resolve")).await;
                                                        ctx.trigger_refresh();
                                                    });
                                                }>{if c.resolved { "Reopen" } else { "Resolve" }}</button>
                                            </div>
                                            <span class="small">{c.body}</span>
                                        </div>
                                    }
                                }
                            </For>
                        }.into_any(),
                        2 => view! {
                            <For each=move || versions.get() key=|v| v.id.clone() let:v>
                                {
                                    let nid = v.node_id.clone();
                                    let vid = v.id.clone();
                                    view! {
                                        <div class="list-row">
                                            <div>
                                                <div class="small"><strong>{format!("v{} ({})", v.version_num, format_bytes(v.size))}</strong></div>
                                                <div class="small muted">{v.note}</div>
                                            </div>
                                            <button class="btn btn-ghost small" on:click=move |_| {
                                                let (a, b) = (nid.clone(), vid.clone());
                                                spawn_local(async move {
                                                    if post_empty::<serde_json::Value>(&format!("/api/nodes/{a}/versions/{b}/restore")).await.is_ok() {
                                                        ctx.notify("Version restored");
                                                        ctx.reload_files();
                                                        ctx.trigger_refresh();
                                                    }
                                                });
                                            }>"Restore"</button>
                                        </div>
                                    }
                                }
                            </For>
                        }.into_any(),
                        _ => view! {
                            <For each=move || activity.get() key=|a| a.id.clone() let:a>
                                <div class="list-row" style="flex-direction:column;align-items:flex-start;gap:2px">
                                    <span class="small"><strong>{a.actor_name}</strong>{" "}{a.action}</span>
                                    <span class="small muted">{format!("{} - {}", a.detail, format_ts(a.created_at))}</span>
                                </div>
                            </For>
                        }.into_any(),
                    },
                }}
            </div>
        </aside>
    }
}
