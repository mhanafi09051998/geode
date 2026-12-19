use crate::api::{get_json, put_json};
use crate::components::craft_editor::CraftEditor;
use crate::components::icons::SvgIcon;
use crate::state::{ActiveModal, AppCtx};
use geode_shared::{
    sheet::eval_cell, DocPayload, FileNode, NodeKind, OfficeDocResp, SaveOfficeReq, SheetPayload,
    SlidePage, SlidesPayload,
};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn OfficeModal(node: FileNode, ctx: AppCtx) -> impl IntoView {
    let lower = node.name.to_ascii_lowercase();
    let is_legacy = lower.ends_with(".gdoc") || lower.ends_with(".gsheet") || lower.ends_with(".gslides");
    let craft_ready = ctx.cfg.get_untracked().is_some_and(|c| match node.kind {
        NodeKind::Doc => c.craft_apps.wordcraft,
        NodeKind::Sheet => c.craft_apps.gridcraft,
        NodeKind::Slides => c.craft_apps.deckcraft,
        _ => false,
    });
    if !is_legacy && craft_ready {
        return view! { <CraftEditor node=node ctx=ctx/> }.into_any();
    }
    let dialog_ref: NodeRef<leptos::html::Dialog> = NodeRef::new();
    Effect::new(move |_| {
        if let Some(d) = dialog_ref.get()
            && !d.open() { let _ = d.show_modal(); }
    });
    let doc_body = RwSignal::new(String::new());
    let doc_title = RwSignal::new(node.name.clone());
    let sheet_rows = RwSignal::new(vec![vec![String::new(); 6]; 12]);
    let slides = RwSignal::new(vec![SlidePage { heading: node.name.clone(), body: String::new(), bg: "#ffffff".into() }]);
    let slide_idx = RwSignal::new(0usize);
    let present = RwSignal::new(false);
    let loaded = RwSignal::new(false);
    let nid = node.id.clone();
    let kind = node.kind;

    spawn_local(async move {
        if let Ok(resp) = get_json::<OfficeDocResp>(&format!("/api/nodes/{nid}/office")).await {
            match kind {
                NodeKind::Doc => {
                    if let Ok(p) = serde_json::from_str::<DocPayload>(&resp.content_json) {
                        doc_title.set(p.title);
                        doc_body.set(p.body);
                    }
                }
                NodeKind::Sheet => {
                    if let Ok(p) = serde_json::from_str::<SheetPayload>(&resp.content_json) {
                        sheet_rows.set(p.rows);
                    }
                }
                NodeKind::Slides => {
                    if let Ok(p) = serde_json::from_str::<SlidesPayload>(&resp.content_json)
                        && !p.slides.is_empty() { slides.set(p.slides); }
                }
                _ => {}
            }
            loaded.set(true);
        }
    });

    let save_id = node.id.clone();
    let save = move |_| {
        let json_str = match kind {
            NodeKind::Doc => serde_json::to_string(&DocPayload { title: doc_title.get_untracked(), body: doc_body.get_untracked() }).unwrap_or_default(),
            NodeKind::Sheet => serde_json::to_string(&SheetPayload { title: doc_title.get_untracked(), rows: sheet_rows.get_untracked() }).unwrap_or_default(),
            NodeKind::Slides => serde_json::to_string(&SlidesPayload { title: doc_title.get_untracked(), slides: slides.get_untracked() }).unwrap_or_default(),
            _ => String::new(),
        };
        let id = save_id.clone();
        spawn_local(async move {
            match put_json::<_, OfficeDocResp>(&format!("/api/nodes/{id}/office"), &SaveOfficeReq { content_json: json_str, note: Some("Saved in browser".into()) }).await {
                Ok(_) => { ctx.notify("Saved new version"); ctx.reload_files(); }
                Err(e) => ctx.notify(e),
            }
        });
    };

    let close = move || ctx.modal.set(ActiveModal::None);

    view! {
        <dialog class="modal modal-lg" node_ref=dialog_ref on:close=move |_| close()>
            <div class="modal-head">
                <h3>{node.name.clone()}</h3>
                <div style="display:flex;gap:8px;align-items:center">
                    {(kind == NodeKind::Slides).then(|| view! {
                        <button class="btn" on:click=move |_| present.update(|v| *v = !*v)>
                            {move || if present.get() { "Edit slides" } else { "Present" }}
                        </button>
                    })}
                    <button class="btn btn-primary" on:click=save>"Save version"</button>
                    <button class="btn-icon" aria-label="Close editor" on:click=move |_| close()>
                        <SvgIcon path="M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z" size=20/>
                    </button>
                </div>
            </div>
            <div class="modal-body">
                {move || if !loaded.get() {
                    view! { <p class="muted">"Loading document..."</p> }.into_any()
                } else {
                    match kind {
                        NodeKind::Doc => view! {
                            <textarea
                                class="doc-editor-area"
                                prop:value=move || doc_body.get()
                                on:input=move |ev| doc_body.set(event_target_value(&ev))
                                placeholder="Start writing..."
                            ></textarea>
                        }.into_any(),
                        NodeKind::Sheet => view! {
                            <p class="small muted" style="margin:0">"Formulas supported: =SUM(A1:A5), =AVG(B1:B4), =MIN(...), =MAX(...), =COUNT(...), or arithmetic like =A1+B2."</p>
                            <div class="sheet-scroll">
                                <table class="sheet-grid">
                                    <thead>
                                        <tr>
                                            <th>"#"</th>
                                            {(0..sheet_rows.get().first().map(|r| r.len()).unwrap_or(6)).map(|c| view! {
                                                <th>{((b'A' + (c as u8)) as char).to_string()}</th>
                                            }).collect_view()}
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {move || {
                                            let rows = sheet_rows.get();
                                            let snapshot = rows.clone();
                                            rows.into_iter().enumerate().map(|(ri, row)| {
                                                let cols = row.into_iter().enumerate().map(|(ci, raw)| {
                                                    let computed = if raw.starts_with('=') { eval_cell(&snapshot, &raw, 0) } else { raw.clone() };
                                                    let title_val = computed.clone();
                                                    view! {
                                                        <td title=title_val>
                                                            <input
                                                                class="sheet-cell-input"
                                                                prop:value=if raw.starts_with('=') { computed } else { raw }
                                                                on:change=move |ev| {
                                                                    let val = event_target_value(&ev);
                                                                    sheet_rows.update(|rs| {
                                                                        if let Some(cell) = rs.get_mut(ri).and_then(|r| r.get_mut(ci)) { *cell = val; }
                                                                    });
                                                                }
                                                            />
                                                        </td>
                                                    }
                                                }).collect_view();
                                                view! { <tr><th>{ri + 1}</th>{cols}</tr> }
                                            }).collect_view()
                                        }}
                                    </tbody>
                                </table>
                            </div>
                        }.into_any(),
                        _ => view! {
                            {move || {
                                let list = slides.get();
                                let idx = slide_idx.get().min(list.len().saturating_sub(1));
                                let cur = list[idx].clone();
                                view! {
                                    <div style="display:flex;gap:8px;align-items:center">
                                        <button class="btn" disabled=idx == 0 on:click=move |_| slide_idx.set(idx.saturating_sub(1))>"Prev"</button>
                                        <span class="small muted">{format!("Slide {} / {}", idx + 1, list.len())}</span>
                                        <button class="btn" disabled=idx + 1 >= list.len() on:click=move |_| slide_idx.set(idx + 1)>"Next"</button>
                                        {(!present.get()).then(|| view! {
                                            <button class="btn" on:click=move |_| {
                                                slides.update(|s| s.push(SlidePage { heading: "New slide".into(), body: String::new(), bg: "#ffffff".into() }));
                                                slide_idx.set(slides.get_untracked().len() - 1);
                                            }>"Add slide"</button>
                                        })}
                                    </div>
                                    {if present.get() {
                                        view! {
                                            <div class="slide-stage" style:background=cur.bg>
                                                <h2>{cur.heading}</h2>
                                                <p>{cur.body}</p>
                                            </div>
                                        }.into_any()
                                    } else {
                                        view! {
                                            <input class="input" prop:value=cur.heading on:input=move |ev| {
                                                let v = event_target_value(&ev);
                                                slides.update(|s| if let Some(p) = s.get_mut(idx) { p.heading = v; });
                                            }/>
                                            <textarea class="doc-editor-area" prop:value=cur.body on:input=move |ev| {
                                                let v = event_target_value(&ev);
                                                slides.update(|s| if let Some(p) = s.get_mut(idx) { p.body = v; });
                                            }></textarea>
                                        }.into_any()
                                    }}
                                }
                            }}
                        }.into_any(),
                    }
                }}
            </div>
        </dialog>
    }.into_any()
}
