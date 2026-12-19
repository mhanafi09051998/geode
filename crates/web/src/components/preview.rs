use crate::components::icons::SvgIcon;
use crate::state::{ActiveModal, AppCtx};
use geode_shared::{format_bytes, FileNode, NodeKind};
use leptos::prelude::*;

#[component]
pub fn PreviewModal(node: FileNode, ctx: AppCtx) -> impl IntoView {
    let dialog_ref: NodeRef<leptos::html::Dialog> = NodeRef::new();
    Effect::new(move |_| {
        if let Some(d) = dialog_ref.get()
            && !d.open() { let _ = d.show_modal(); }
    });
    let close = move || ctx.modal.set(ActiveModal::None);
    let url = format!("/api/nodes/{}/download?inline=1", node.id);
    let dl_url = format!("/api/nodes/{}/download", node.id);

    view! {
        <dialog
            class="modal modal-lg"
            node_ref=dialog_ref
            on:close=move |_| close()
            on:click=move |ev: web_sys::MouseEvent| {
                if let Some(d) = dialog_ref.get()
                    && ev.target() == Some(d.into()) { close(); }
            }
        >
            <div class="modal-head">
                <h3>{node.name.clone()}</h3>
                <div style="display:flex;gap:8px;align-items:center">
                    <a class="btn btn-primary" href=dl_url download=node.name.clone()>"Download"</a>
                    <button class="btn-icon" aria-label="Close preview" on:click=move |_| close()>
                        <SvgIcon path="M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z" size=20/>
                    </button>
                </div>
            </div>
            <div class="modal-body">
                {match node.kind {
                    NodeKind::Image => view! { <img class="preview-media" src=url alt=node.name.clone()/> }.into_any(),
                    NodeKind::Video => view! { <video class="preview-media" src=url controls></video> }.into_any(),
                    NodeKind::Audio => view! { <audio src=url controls style="width:100%"></audio> }.into_any(),
                    NodeKind::Pdf | NodeKind::Code => view! { <iframe class="preview-frame" src=url title=node.name.clone()></iframe> }.into_any(),
                    _ => view! {
                        <div class="empty-state">
                            <p>{format!("{} ({})", node.mime, format_bytes(node.size))}</p>
                            <a class="btn btn-primary" href=format!("/api/nodes/{}/download", node.id) download=node.name.clone()>"Download file"</a>
                        </div>
                    }.into_any(),
                }}
            </div>
        </dialog>
    }
}
