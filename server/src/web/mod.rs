//! Axum router, shared `AppState`, embedded static assets.

pub mod routes;
pub mod sse;
pub mod templates;

use std::sync::Arc;

use axum::Router;
use axum::routing::get;
use tokio::sync::{broadcast, mpsc};

use crate::config::Config;
use crate::db::Db;
use crate::imap::ImapCommand;
use crate::sender::SenderRegistry;
pub use sse::UiEvent;

/// Shared state handed to every task and handler. Cheap to clone.
#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub db: Db,
    pub senders: Arc<SenderRegistry>,
    pub ui_tx: broadcast::Sender<UiEvent>,
    pub imap_tx: mpsc::Sender<ImapCommand>,
}

/// Built frontend (`web/dist`), embedded at compile time in release builds.
#[derive(rust_embed::RustEmbed)]
#[folder = "../web/dist"]
#[allow_missing = true]
pub struct Assets;

/// Full application router. Other sessions add spec §8 routes in `routes.rs`.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(routes::healthz))
        .route("/", get(routes::index))
        .fallback(routes::static_asset)
        .layer(tower_http::trace::TraceLayer::new_for_http())
        .with_state(state)
}

/// Task 3: serve HTTP until `shutdown` resolves.
pub async fn serve(
    state: AppState,
    listener: tokio::net::TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown)
        .await
}
