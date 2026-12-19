mod auth;
mod auth_otp;
mod blobs;
mod collab;
mod config;
mod db;
mod files;
mod files_dl;
mod mail;
mod office;
mod office_templates;
mod perm;
mod sharing;
mod social;
mod state;
mod upload;
mod versions;
mod webdav;
mod wopi;
mod ws;

#[cfg(test)]
mod tests;

use crate::config::Config;
use crate::mail::Mailer;
use crate::state::AppState;
use axum::extract::DefaultBodyLimit;
use axum::routing::{any, delete, get, patch, post, put};
use axum::{Json, Router};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

pub fn build_app(st: AppState) -> Router {
    let index = st.cfg.static_dir.join("index.html");
    let static_svc = ServeDir::new(&st.cfg.static_dir).not_found_service(ServeFile::new(index));
    let api = Router::new()
        .route("/health", get(|| async { Json(serde_json::json!({ "ok": true, "app": "Geode" })) }))
        .route("/config", get(auth::public_config))
        .route("/auth/otp/request", post(auth_otp::otp_request))
        .route("/auth/otp/verify", post(auth_otp::otp_verify))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/me", get(auth::me))
        .route("/auth/webdav-password", post(auth::create_webdav_password))
        .route("/nodes", get(files::list_nodes))
        .route("/nodes/folder", post(files::create_folder))
        .route("/nodes/office", post(office::create_office))
        .route("/nodes/trash/empty", post(files_dl::empty_trash))
        .route("/nodes/{id}", get(files::get_node).delete(files_dl::delete_node))
        .route("/nodes/{id}/rename", patch(files::rename_node))
        .route("/nodes/{id}/move", patch(files::move_node))
        .route("/nodes/{id}/copy", post(files::copy_node))
        .route("/nodes/{id}/star", patch(files::star_node))
        .route("/nodes/{id}/color", patch(files::color_node))
        .route("/nodes/{id}/trash", post(files_dl::trash_node))
        .route("/nodes/{id}/restore", post(files_dl::restore_node))
        .route("/nodes/{id}/download", get(files_dl::download_node))
        .route("/nodes/{id}/office", get(office::get_office).put(office::save_office))
        .route("/nodes/{id}/binary", put(office::save_binary))
        .route("/nodes/{id}/export-copy", post(office::export_copy))
        .route("/nodes/{id}/wopi", get(wopi::wopi_session))
        .route("/nodes/{id}/versions", get(versions::list_versions))
        .route("/nodes/{id}/versions/{vid}/restore", post(versions::restore_version))
        .route("/nodes/{id}/versions/{vid}/download", get(versions::download_version))
        .route("/nodes/{id}/shares", post(sharing::add_share))
        .route("/nodes/{id}/shares/{uid}", delete(sharing::remove_share))
        .route("/nodes/{id}/links", post(sharing::create_link))
        .route("/nodes/{id}/links/{tok}", delete(sharing::delete_link))
        .route("/nodes/{id}/comments", get(social::list_comments).post(social::add_comment))
        .route("/nodes/{id}/comments/{cid}/resolve", post(social::resolve_comment))
        .route("/nodes/{id}/activity", get(social::list_activity))
        .route("/uploads/simple", post(upload::direct_upload))
        .route("/uploads/init", post(upload::init_upload))
        .route("/uploads/{id}/chunk", put(upload::upload_chunk))
        .route("/uploads/{id}/complete", post(upload::complete_upload))
        .route("/drives", get(sharing::list_drives).post(sharing::create_drive))
        .route("/drives/{id}/members", post(sharing::add_drive_member))
        .route("/search", get(social::search_nodes))
        .route("/public/{token}", get(sharing::public_link_info))
        .route("/public/{token}/verify", post(sharing::public_link_verify))
        .route("/public/{token}/download", get(sharing::public_link_download))
        .route("/admin/users", get(social::admin_list_users))
        .route("/admin/users/{id}", patch(social::admin_update_user))
        .route("/ws", get(ws::ws_handler))
        .route("/ws/doc/{id}", get(collab::doc_ws_handler));

    let craft_svc = ServeDir::new(&st.cfg.craft_dir);
    Router::new()
        .nest("/api", api)
        .nest_service("/apps", craft_svc)
        .route("/wopi/files/{id}", get(wopi::wopi_check_file_info))
        .route("/wopi/files/{id}/contents", get(wopi::wopi_get_contents).post(wopi::wopi_put_contents))
        .route("/webdav", any(webdav::handle_webdav))
        .route("/webdav/{*path}", any(webdav::handle_webdav))
        .fallback_service(static_svc)
        .layer(DefaultBodyLimit::max(256 * 1024 * 1024))
        .layer(CorsLayer::permissive())
        .with_state(st)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let cfg = Config::from_env();
    let conn = db::open_and_migrate(&cfg.data_dir)?;
    let mailer = Mailer::from_config(&cfg)?;
    if mailer.is_dev_log() {
        tracing::warn!("GEODE_DEV_LOG_OTP is enabled: OTP codes are logged and returned for local testing only");
    } else if !mailer.ready() {
        tracing::warn!("SMTP_HOST is empty: Email OTP sign-in requires SMTP configuration");
    }
    let mut wopi_secret = [0u8; 32];
    getrandom::fill(&mut wopi_secret).map_err(|e| anyhow::anyhow!("CSPRNG error: {e}"))?;
    let (events, _) = broadcast::channel(256);
    let bind = cfg.bind.clone();
    let st = AppState {
        cfg: Arc::new(cfg),
        db: Arc::new(Mutex::new(conn)),
        events,
        wopi_secret: Arc::new(wopi_secret),
        mailer: Arc::new(mailer),
        collab: Arc::new(collab::CollabHub::new()),
    };
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!("Geode listening on http://{bind}");
    axum::serve(listener, build_app(st))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
            tracing::info!("Shutting down Geode");
        })
        .await?;
    Ok(())
}
