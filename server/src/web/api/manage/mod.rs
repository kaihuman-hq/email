//! Mobile v2 manage API (WP-S4; `docs/plans/mobile2-plan.md`, section 3): rules, projects,
//! activity, outbox, unsubscribe, prefs, signatures, senders, sync problems. Merged by
//! `api::private_routes()`. Each submodule owns its routes; shapes live in `model.rs`.

use axum::Router;

use crate::web::AppState;

pub mod activity;
pub mod model;
pub mod outbox;
pub mod prefs;
pub mod projects;
pub mod rules;
pub mod senders;
pub mod signatures;
pub mod sync;
pub mod unsubscribe;

/// All WP-S4 routes (paths relative to `/api/v1`).
pub fn routes() -> Router<AppState> {
    Router::new()
        .merge(activity::routes())
        .merge(projects::routes())
        .merge(rules::routes())
        .merge(senders::routes())
        .merge(outbox::routes())
        .merge(unsubscribe::routes())
        .merge(prefs::routes())
        .merge(signatures::routes())
        .merge(sync::routes())
}
