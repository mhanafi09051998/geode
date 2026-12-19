use crate::api::{post_json, set_token_remember, toggle_theme};
use crate::components::icons::{GeodeLogo, SvgIcon};
use crate::state::AppCtx;
use geode_shared::{AuthResp, OtpRequestReq, OtpRequestResp, OtpVerifyReq};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn HomePage(ctx: AppCtx) -> impl IntoView {
    let email = RwSignal::new(String::new());
    let code = RwSignal::new(String::new());
    let remember = RwSignal::new(true);
    let step = RwSignal::new(0u8); // 0 = email, 1 = code
    let busy = RwSignal::new(false);
    let err = RwSignal::new(Option::<String>::None);
    let info = RwSignal::new(Option::<String>::None);
    let dev_code = RwSignal::new(Option::<String>::None);

    let send_otp = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let em = email.get_untracked().trim().to_string();
        if em.is_empty() {
            err.set(Some("Enter your email address.".into()));
            return;
        }
        busy.set(true);
        err.set(None);
        info.set(None);
        spawn_local(async move {
            match post_json::<_, OtpRequestResp>("/api/auth/otp/request", &OtpRequestReq { email: em }).await {
                Ok(resp) => {
                    info.set(Some(resp.message));
                    dev_code.set(resp.dev_code);
                    step.set(1);
                }
                Err(e) => err.set(Some(e)),
            }
            busy.set(false);
        });
    };

    let verify_otp = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let em = email.get_untracked().trim().to_string();
        let cd = code.get_untracked().trim().to_string();
        if cd.len() != 6 {
            err.set(Some("Enter the 6-digit verification code.".into()));
            return;
        }
        busy.set(true);
        err.set(None);
        spawn_local(async move {
            let rem = remember.get_untracked();
            let body = OtpVerifyReq { email: em, code: cd, name: None, remember: rem };
            match post_json::<_, AuthResp>("/api/auth/otp/verify", &body).await {
                Ok(resp) => {
                    set_token_remember(Some(&resp.token), rem);
                    ctx.user.set(Some(resp.user));
                    ctx.reload_drives();
                    ctx.reload_files();
                }
                Err(e) => err.set(Some(e)),
            }
            busy.set(false);
        });
    };

    let install_cmd = "curl -fsSL https://raw.githubusercontent.com/mhanafi09051998/geode/main/deploy/install.sh | bash";

    view! {
        <div class="home-page">
            <header class="home-nav">
                <a class="brand-row" href="/">
                    <GeodeLogo size=30/>
                    <span>"Geode"</span>
                </a>
                <nav class="home-nav-actions">
                    <a class="btn btn-ghost" href="https://github.com/mhanafi09051998/geode" target="_blank" rel="noreferrer">"GitHub"</a>
                    <button class="btn-icon" title="Toggle theme" on:click=move |_| toggle_theme()>
                        <SvgIcon path="M12 3a9 9 0 1 0 9 9c0-.46-.04-.92-.1-1.36a5.389 5.389 0 0 1-4.4 2.26 5.403 5.403 0 0 1-3.14-9.8c-.44-.06-.9-.1-1.36-.1z"/>
                    </button>
                </nav>
            </header>

            <main>
                <section class="home-hero">
                    <div>
                        <span class="home-kicker">"Open Source | Fullstack Rust | Self-Hosted"</span>
                        <h1 class="home-title">"Your own cloud drive, with nothing left behind."</h1>
                        <p class="home-lead">
                            "Geode gives you Google Drive workflows on your own VPS. Store files with SHA-256 deduplication, edit docs, spreadsheets, and slides in the browser, share password-protected links, and mount via WebDAV."
                        </p>
                        <div class="home-meta">
                            <span>"No passwords or signup forms"</span>
                            <span>"Single Rust + WASM stack"</span>
                            <span>"MIT Licensed"</span>
                        </div>
                    </div>

                    <div class="otp-card">
                        <h2>"Sign in with email"</h2>
                        <p class="otp-sub">
                            "Enter your email to receive a 6-digit code. New accounts are created automatically."
                        </p>
                        {move || err.get().map(|m| view! { <div class="otp-alert error" role="alert">{m}</div> })}
                        {move || info.get().map(|m| view! { <div class="otp-alert">{m}</div> })}
                        {move || dev_code.get().map(|c| view! {
                            <div class="otp-alert mono">{"Local dev code: "}{c}</div>
                        })}
                        {move || if step.get() == 0 {
                            view! {
                                <form on:submit=send_otp>
                                    <div class="otp-field">
                                        <label for="otp-email">"Email address"</label>
                                        <input
                                            id="otp-email"
                                            class="input"
                                            type="email"
                                            required
                                            placeholder="you@example.com"
                                            prop:value=move || email.get()
                                            on:input=move |ev| email.set(event_target_value(&ev))
                                        />
                                    </div>
                                    <div class="otp-actions">
                                        <button class="btn btn-primary" type="submit" disabled=move || busy.get()>
                                            {move || if busy.get() { "Sending code..." } else { "Send sign-in code" }}
                                        </button>
                                    </div>
                                </form>
                            }.into_any()
                        } else {
                            view! {
                                <form on:submit=verify_otp>
                                    <div class="otp-field">
                                        <label for="otp-code">"6-digit code sent to " {move || email.get()}</label>
                                        <input
                                            id="otp-code"
                                            class="input otp-code-input"
                                            type="text"
                                            inputmode="numeric"
                                            maxlength="6"
                                            required
                                            placeholder="000000"
                                            prop:value=move || code.get()
                                            on:input=move |ev| code.set(event_target_value(&ev))
                                        />
                                    </div>
                                    <label style="display:flex;align-items:center;gap:8px;font-size:13px;margin:0 0 12px;cursor:pointer">
                                        <input
                                            type="checkbox"
                                            prop:checked=move || remember.get()
                                            on:change=move |ev| remember.set(event_target_checked(&ev))
                                        />
                                        <span>"Ingat saya 7 hari ke depan"</span>
                                    </label>
                                    <div class="otp-actions">
                                        <button class="btn btn-primary" type="submit" disabled=move || busy.get()>
                                            {move || if busy.get() { "Verifying..." } else { "Verify and open Drive" }}
                                        </button>
                                        <button class="btn btn-ghost" type="button" on:click=move |_| { step.set(0); code.set(String::new()); err.set(None); }>
                                            "Use a different email"
                                        </button>
                                    </div>
                                </form>
                            }.into_any()
                        }}
                    </div>
                </section>

                <section class="home-features">
                    <h3>"Built to replace closed cloud storage"</h3>
                    <div class="feature-grid">
                        <article class="feature-card">
                            <SvgIcon path="M10 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z" size=24/>
                            <h4>"Resumable Storage & Versions"</h4>
                            <p>"Chunked uploads, SHA-256 content deduplication, folder ZIP export, HTTP Range streaming, and one-click version restore."</p>
                        </article>
                        <article class="feature-card">
                            <SvgIcon path="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8l-6-6zm2 14H8v-2h8v2zm0-4H8v-2h8v2z" size=24/>
                            <h4>"Docs, Sheets, and Slides"</h4>
                            <p>"Create and edit native documents, formula-enabled spreadsheets, and presentations right inside Geode, plus optional WOPI office editing."</p>
                        </article>
                        <article class="feature-card">
                            <SvgIcon path="M18 16.08c-.76 0-1.44.3-1.96.77L8.91 12.7c.05-.23.09-.46.09-.7s-.04-.47-.09-.7l7.05-4.11c.54.5 1.25.81 2.04.81a3 3 0 1 0-3-3c0 .24.04.47.09.7L8.04 9.81a3 3 0 1 0 0 4.38l7.12 4.16c-.05.21-.08.43-.08.65a3 3 0 1 0 3-2.92z" size=24/>
                            <h4>"Sharing & Shared Drives"</h4>
                            <p>"Grant owner, editor, commenter, or viewer access. Create public links with optional passwords, download control, and expiration."</p>
                        </article>
                        <article class="feature-card">
                            <SvgIcon path="M15.5 14h-.79l-.28-.27A6.47 6.47 0 0 0 16 9.5 6.5 6.5 0 1 0 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 5 1.5-1.5-5-5z" size=24/>
                            <h4>"FTS5 Search & WebDAV"</h4>
                            <p>"Search filenames and document contents instantly with SQLite FTS5. Mount your drive on Windows, macOS, or Linux using an app password."</p>
                        </article>
                    </div>
                </section>

                <section class="deploy-strip">
                    <div class="deploy-box">
                        <div>
                            <strong>"Deploy on your own VPS"</strong>
                            <p class="muted small" style="margin:4px 0 0">
                                "Ubuntu or Debian with Docker and automatic TLS via Caddy or your existing reverse proxy."
                            </p>
                        </div>
                        <code class="deploy-cmd mono">{install_cmd}</code>
                    </div>
                </section>
            </main>

            <footer class="home-footer">
                "Geode Open Source Cloud Drive | Fullstack Rust (Axum, SQLite FTS5, Leptos WASM)"
            </footer>
        </div>
    }
}
