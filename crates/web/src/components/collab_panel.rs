use crate::api::{format_ts, get_json, post_empty, post_json};
use crate::state::AppCtx;
use geode_shared::{format_bytes, CollabPeer, CommentItem, CommentReq, FileVersion};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn CollabPanel(
    node_id: String,
    peers: RwSignal<Vec<CollabPeer>>,
    comments: RwSignal<Vec<CommentItem>>,
    on_restore: Callback<()>,
    ctx: AppCtx,
) -> impl IntoView {
    let tab = RwSignal::new(0u8);
    let versions = RwSignal::new(Vec::<FileVersion>::new());
    let draft = RwSignal::new(String::new());

    let nid_load = node_id.clone();
    Effect::new(move |_| {
        let _ = ctx.refresh_tick.get();
        let id = nid_load.clone();
        spawn_local(async move {
            if let Ok(c) = get_json::<Vec<CommentItem>>(&format!("/api/nodes/{id}/comments")).await {
                comments.set(c);
            }
            if let Ok(v) = get_json::<Vec<FileVersion>>(&format!("/api/nodes/{id}/versions")).await {
                versions.set(v);
            }
        });
    });

    let nid_post = node_id.clone();

    view! {
        <aside class="collab-side">
            <div class="inspector-tabs">
                <button class=move || if tab.get() == 0 { "tab-btn active" } else { "tab-btn" } on:click=move |_| tab.set(0)>
                    {move || format!("People ({})", peers.get().len())}
                </button>
                <button class=move || if tab.get() == 1 { "tab-btn active" } else { "tab-btn" } on:click=move |_| tab.set(1)>
                    {move || format!("Chat ({})", comments.get().len())}
                </button>
                <button class=move || if tab.get() == 2 { "tab-btn active" } else { "tab-btn" } on:click=move |_| tab.set(2)>"Versions"</button>
            </div>
            <div class="inspector-body">
                {move || match tab.get() {
                    0 => view! {
                        <p class="small muted" style="margin:0">"Active collaborators in this file right now."</p>
                        <For each=move || peers.get() key=|p| format!("{}-{}", p.user_id, p.editing) let:p>
                            <div class="list-row">
                                <div style="display:flex;align-items:center;gap:8px;min-width:0">
                                    <span class="peer-dot" style:background=p.color>{p.name.chars().next().unwrap_or('U').to_ascii_uppercase().to_string()}</span>
                                    <div style="min-width:0">
                                        <div class="small" style="font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">{p.name}</div>
                                        <div class="small muted">{if p.editing { format!("{} - editing", p.role.as_str()) } else { p.role.as_str().to_string() }}</div>
                                    </div>
                                </div>
                                {p.editing.then(|| view! { <span class="editing-pill">"Editing"</span> })}
                            </div>
                        </For>
                    }.into_any(),
                    1 => {
                        let nid_c = nid_post.clone();
                        let add_comment = move |ev: web_sys::SubmitEvent| {
                            ev.prevent_default();
                            let body = draft.get_untracked().trim().to_string();
                            if body.is_empty() {
                                return;
                            }
                            let id = nid_c.clone();
                            spawn_local(async move {
                                if post_json::<_, CommentItem>(&format!("/api/nodes/{id}/comments"), &CommentReq { body }).await.is_ok() {
                                    draft.set(String::new());
                                } else {
                                    ctx.notify("Failed to post comment");
                                }
                            });
                        };
                        view! {
                        <form on:submit=add_comment style="display:flex;gap:6px">
                            <input
                                class="input"
                                placeholder="Add comment..."
                                prop:value=move || draft.get()
                                on:input=move |ev| draft.set(event_target_value(&ev))
                            />
                            <button class="btn btn-primary small" type="submit">"Post"</button>
                        </form>
                        <For each=move || comments.get() key=|c| format!("{}-{}", c.id, c.resolved) let:c>
                            {
                                let nid = c.node_id.clone();
                                let cid = c.id.clone();
                                view! {
                                    <div class="list-row" style="flex-direction:column;align-items:stretch">
                                        <div style="display:flex;justify-content:space-between;align-items:center">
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
                                        <span class="small muted">{format_ts(c.created_at)}</span>
                                    </div>
                                }
                            }
                        </For>
                    }.into_any()
                    },
                    _ => view! {
                        <For each=move || versions.get() key=|v| v.id.clone() let:v>
                            {
                                let nid = v.node_id.clone();
                                let vid = v.id.clone();
                                view! {
                                    <div class="list-row">
                                        <div>
                                            <div class="small"><strong>{format!("v{} ({})", v.version_num, format_bytes(v.size))}</strong></div>
                                            <div class="small muted">{format!("{} - {}", v.note, format_ts(v.created_at))}</div>
                                        </div>
                                        <button class="btn btn-ghost small" on:click=move |_| {
                                            let (a, b) = (nid.clone(), vid.clone());
                                            spawn_local(async move {
                                                if post_empty::<serde_json::Value>(&format!("/api/nodes/{a}/versions/{b}/restore")).await.is_ok() {
                                                    ctx.notify("Version restored");
                                                    ctx.reload_files();
                                                    ctx.trigger_refresh();
                                                    on_restore.run(());
                                                }
                                            });
                                        }>"Restore"</button>
                                    </div>
                                }
                            }
                        </For>
                    }.into_any(),
                }}
            </div>
        </aside>
    }
}
