use crate::api::{post_empty, set_token, toggle_theme};
use crate::components::icons::{GeodeLogo, SvgIcon};
use crate::state::{ActiveModal, AppCtx};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn Topbar(ctx: AppCtx) -> impl IntoView {
    let on_logout = move |_| {
        spawn_local(async move {
            let _: Result<serde_json::Value, _> = post_empty("/api/auth/logout").await;
            set_token(None);
            ctx.user.set(None);
            ctx.items.set(vec![]);
            ctx.selected.set(None);
            ctx.inspector_open.set(false);
        });
    };

    view! {
        <header class="topbar">
            <div class="topbar-brand">
                <GeodeLogo size=28/>
                <span>"Geode"</span>
            </div>

            <div class="search-bar" role="search">
                <SvgIcon path="M15.5 14h-.79l-.28-.27A6.47 6.47 0 0 0 16 9.5 6.5 6.5 0 1 0 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 5 1.5-1.5-5-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z"/>
                <input
                    type="search"
                    aria-label="Search in Geode"
                    placeholder="Search in Geode"
                    prop:value=move || ctx.search_q.get()
                    on:input=move |ev| {
                        ctx.search_q.set(event_target_value(&ev));
                        ctx.reload_files();
                    }
                />
                <select
                    aria-label="Filter by type"
                    prop:value=move || ctx.kind_filter.get()
                    on:change=move |ev| {
                        ctx.kind_filter.set(event_target_value(&ev));
                        ctx.reload_files();
                    }
                >
                    <option value="all">"All types"</option>
                    <option value="folder">"Folders"</option>
                    <option value="doc">"Documents"</option>
                    <option value="sheet">"Spreadsheets"</option>
                    <option value="slides">"Presentations"</option>
                    <option value="pdf">"PDFs"</option>
                    <option value="image">"Images"</option>
                    <option value="video">"Videos"</option>
                    <option value="code">"Code / Text"</option>
                </select>
            </div>

            <div class="topbar-right">
                <button class="btn-icon" title="WebDAV app password" aria-label="WebDAV settings" on:click=move |_| ctx.modal.set(ActiveModal::Webdav)>
                    <SvgIcon path="M4 6h16v2H4zm0 5h16v2H4zm0 5h16v2H4z"/>
                </button>
                <button class="btn-icon" title="Toggle theme" aria-label="Toggle theme" on:click=move |_| toggle_theme()>
                    <SvgIcon path="M12 3a9 9 0 1 0 9 9c0-.46-.04-.92-.1-1.36a5.389 5.389 0 0 1-4.4 2.26 5.403 5.403 0 0 1-3.14-9.8c-.44-.06-.9-.1-1.36-.1z"/>
                </button>
                <button class="btn-icon" title="Toggle details panel" aria-label="Details" on:click=move |_| ctx.inspector_open.update(|v| *v = !*v)>
                    <SvgIcon path="M11 7h2v2h-2zm0 4h2v6h-2zm1-9C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8z"/>
                </button>
                {move || ctx.user.get().map(|u| {
                    let init = u.name.chars().next().unwrap_or('U').to_ascii_uppercase().to_string();
                    view! {
                        <span class="user-pill" title=u.email.clone()>
                            <span class="avatar">{init}</span>
                            <span>{u.name}</span>
                        </span>
                    }
                })}
                <button class="btn btn-ghost" on:click=on_logout>"Sign out"</button>
            </div>
        </header>
    }
}
