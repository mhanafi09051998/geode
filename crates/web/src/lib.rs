mod api;
mod components;
mod state;

use api::get_json;
use components::dialogs::{
    AdminModal, ConfirmDeleteModal, MoveModal, NewDriveModal, NewFolderModal, RenameModal,
    WebdavModal,
};
use components::dialogs_share::ShareModal;
use components::file_list::FileList;
use components::home::HomePage;
use components::inspector::Inspector;
use components::office::OfficeModal;
use components::preview::PreviewModal;
use components::share_view::PublicShareView;
use components::sidebar::Sidebar;
use components::topbar::Topbar;
use geode_shared::{PublicConfigResp, UserInfo};
use leptos::prelude::*;
use state::{ActiveModal, AppCtx};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[wasm_bindgen(start)]
pub fn start() {
    mount_to_body(App);
}

#[component]
fn App() -> impl IntoView {
    let pathname = web_sys::window()
        .and_then(|w| w.location().pathname().ok())
        .unwrap_or_else(|| "/".into());
    if let Some(token) = pathname.strip_prefix("/s/").filter(|s| !s.is_empty()) {
        return view! { <PublicShareView token=token.to_string()/> }.into_any();
    }

    let ctx = AppCtx::new();
    let checking = RwSignal::new(true);

    spawn_local(async move {
        if let Ok(cfg) = get_json::<PublicConfigResp>("/api/config").await {
            ctx.cfg.set(Some(cfg));
        }
        if let Ok(me) = get_json::<UserInfo>("/api/auth/me").await {
            ctx.user.set(Some(me));
            ctx.reload_drives();
            ctx.reload_files();
            connect_ws(ctx);
        }
        checking.set(false);
    });

    view! {
        {move || {
            if checking.get() {
                view! { <div class="share-page"><p class="muted">"Loading Geode..."</p></div> }.into_any()
            } else if ctx.user.get().is_none() {
                view! { <HomePage ctx=ctx/> }.into_any()
            } else {
                view! {
                    <div class=move || if ctx.inspector_open.get() { "app-shell with-inspector" } else { "app-shell" }>
                        <Topbar ctx=ctx/>
                        <Sidebar ctx=ctx/>
                        <FileList ctx=ctx/>
                        {move || ctx.inspector_open.get().then(|| view! { <Inspector ctx=ctx/> })}
                    </div>
                    {move || match ctx.modal.get() {
                        ActiveModal::None => ().into_any(),
                        ActiveModal::NewFolder => view! { <NewFolderModal ctx=ctx/> }.into_any(),
                        ActiveModal::NewDrive => view! { <NewDriveModal ctx=ctx/> }.into_any(),
                        ActiveModal::Rename(n) => view! { <RenameModal node=n ctx=ctx/> }.into_any(),
                        ActiveModal::Move(n) => view! { <MoveModal node=n ctx=ctx/> }.into_any(),
                        ActiveModal::TrashConfirm(n) => view! { <ConfirmDeleteModal node=n permanent=false ctx=ctx/> }.into_any(),
                        ActiveModal::PurgeConfirm(n) => view! { <ConfirmDeleteModal node=n permanent=true ctx=ctx/> }.into_any(),
                        ActiveModal::Share(n) => view! { <ShareModal node=n ctx=ctx/> }.into_any(),
                        ActiveModal::Preview(n) => view! { <PreviewModal node=n ctx=ctx/> }.into_any(),
                        ActiveModal::Office(n) => view! { <OfficeModal node=n ctx=ctx/> }.into_any(),
                        ActiveModal::Webdav => view! { <WebdavModal ctx=ctx/> }.into_any(),
                        ActiveModal::Admin => view! { <AdminModal ctx=ctx/> }.into_any(),
                    }}
                    {move || ctx.upload_status.get().map(|s| view! { <div class="upload-queue small">{s}</div> })}
                    {move || ctx.toast.get().map(|msg| view! { <div class="toast" role="status">{msg}</div> })}
                }.into_any()
            }
        }}
    }.into_any()
}

fn connect_ws(ctx: AppCtx) {
    let Some(w) = web_sys::window() else { return; };
    let loc = w.location();
    let proto = if loc.protocol().unwrap_or_default() == "https:" { "wss" } else { "ws" };
    let host = loc.host().unwrap_or_default();
    let url = format!("{proto}://{host}/api/ws");
    if let Ok(ws) = web_sys::WebSocket::new(&url) {
        let onmsg = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |_| {
            ctx.reload_files();
            ctx.trigger_refresh();
        });
        ws.set_onmessage(Some(onmsg.as_ref().unchecked_ref()));
        onmsg.forget();
        let _ = Box::leak(Box::new(ws));
    }
}
