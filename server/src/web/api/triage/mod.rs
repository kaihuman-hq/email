//! Mobile v2 triage API (WP-S3; `docs/plans/mobile2-plan.md`, section 3): new ops, list
//! views, thread doc, send fields, rsvp, agenda, config. Merged by `api::private_routes()`.

use axum::Router;
use axum::routing::{get, post};

use crate::web::AppState;

pub mod agenda;
pub mod config;
pub mod rsvp;

/// WP-S3's routes; `api/mod.rs` is not edited again.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/threads/{id}/rsvp", post(rsvp::rsvp))
        .route("/agenda", get(agenda::agenda))
        .route("/config", get(config::config))
}
