//! Mobile v2 manage API (WP-S4; `docs/plans/mobile2-plan.md`, section 3): rules, projects,
//! activity, outbox, unsubscribe, prefs, signatures, senders, sync problems. Merged by
//! `api::private_routes()`.

use axum::Router;

use crate::web::AppState;

/// WP-S4 adds its routes here; `api/mod.rs` is not edited again.
pub fn routes() -> Router<AppState> {
    Router::new()
}
