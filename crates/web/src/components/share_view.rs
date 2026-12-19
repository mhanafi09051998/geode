use crate::api::{get_json, post_json};
use crate::components::icons::{GeodeLogo, KindIcon};
use geode_shared::{format_bytes, LinkAccessReq, PublicLinkInfoResp};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn PublicShareView(token: String) -> impl IntoView {
    let info = RwSignal::new(Option::<PublicLinkInfoResp>::None);
    let err = RwSignal::new(Option::<String>::None);
    let password = RwSignal::new(String::new());
    let unlocked = RwSignal::new(false);
    let tok_load = token.clone();
    let tok_btn = token.clone();
    let tok_verify = token.clone();

    spawn_local(async move {
        match get_json::<PublicLinkInfoResp>(&format!("/api/public/{tok_load}")).await {
            Ok(data) => {
                if !data.needs_password { unlocked.set(true); }
                info.set(Some(data));
            }
            Err(e) => err.set(Some(e)),
        }
    });

    view! {
        <div class="share-page">
            <div class="share-card">
                <a class="brand-row" href="/"><GeodeLogo size=26/><span>"Geode"</span></a>
                {move || err.get().map(|m| view! { <div class="otp-alert error" role="alert">{m}</div> })}
                {move || match info.get() {
                    None => view! { <p class="muted">"Loading shared item..."</p> }.into_any(),
                    Some(data) if data.expired => view! { <p>"This shared link has expired."</p> }.into_any(),
                    Some(data) if !unlocked.get() => {
                        let tv = tok_verify.clone();
                        let unlock = move |ev: web_sys::SubmitEvent| {
                            ev.prevent_default();
                            let t = tv.clone();
                            let pw = password.get_untracked();
                            err.set(None);
                            spawn_local(async move {
                                match post_json::<_, serde_json::Value>(&format!("/api/public/{t}/verify"), &LinkAccessReq { password: pw }).await {
                                    Ok(_) => unlocked.set(true),
                                    Err(e) => err.set(Some(e)),
                                }
                            });
                        };
                        view! {
                        <form on:submit=unlock>
                            <h3 style="margin:0 0 6px">{data.name.clone()}</h3>
                            <p class="muted small" style="margin:0 0 12px">"Enter password to access this shared file."</p>
                            <input class="input" type="password" required placeholder="Link password" prop:value=move || password.get() on:input=move |ev| password.set(event_target_value(&ev))/>
                            <div style="margin-top:12px">
                                <button class="btn btn-primary" type="submit">"Unlock"</button>
                            </div>
                        </form>
                        }.into_any()
                    }
                    Some(data) => {
                        let pw_q = password.get();
                        let dl_url = if pw_q.is_empty() {
                            format!("/api/public/{tok_btn}/download")
                        } else {
                            let enc = js_sys::encode_uri_component(&pw_q).as_string().unwrap_or(pw_q);
                            format!("/api/public/{tok_btn}/download?password={enc}")
                        };
                        view! {
                            <div style="display:flex;align-items:center;gap:12px">
                                <KindIcon kind=data.kind/>
                                <div>
                                    <h3 style="margin:0">{data.name.clone()}</h3>
                                    <p class="muted small" style="margin:2px 0 0">{format_bytes(data.size)}</p>
                                </div>
                            </div>
                            {if data.allow_download {
                                view! { <a class="btn btn-primary" href=dl_url download=data.name.clone()>"Download"</a> }.into_any()
                            } else {
                                view! { <p class="muted small">"Downloads are disabled for this link."</p> }.into_any()
                            }}
                        }.into_any()
                    }
                }}
            </div>
        </div>
    }
}
