//! Mobile JSON API under `/api/v1` (plan: `docs/plans/mobile-plan.md`, section 3).
//!
//! `router()` is merged into `web::limited_routes`; `public_routes()` is the part that needs no
//! session (WP-S2 exempts it from auth and adds `/pair`). Other work packages add one
//! `.merge(..)` / `.route(..)` line each in `router()` / `public_routes()`.

use axum::{
    Json, Router,
    routing::{delete, get, post},
};
pub mod actions;
pub mod conv;
pub mod home;
pub mod identities;
pub mod list;
pub mod manage;
pub mod model;
pub mod screener;
pub mod search;
pub mod send;
pub mod thread;
pub mod triage;
pub mod widget;
pub mod zero;

use serde_json::{Value, json};

use super::{
    AppState, attachments, compose, draft_routes, mock, routes, settings_routes, upload_routes,
    zero_routes,
};

mod device;
mod pair;

/// Routes that need a session (cookie, or Bearer once WP-S2 lands).
pub fn router() -> Router<AppState> {
    Router::new().nest("/api/v1", private_routes().merge(public_routes()))
}

fn private_routes() -> Router<AppState> {
    Router::new()
        .route("/home", get(home::home))
        .route("/widget", get(widget::widget))
        .route("/list/{view}", get(list::list))
        .route("/screener", get(screener::screener))
        .route("/threads/{id}", get(thread::thread))
        .route("/messages/{id}/html", get(thread::html))
        .route("/search", get(search::search))
        .route(
            "/messages/{gm_msgid}/attachments/{n}",
            get(attachments::download),
        )
        .route("/identities", get(identities::identities))
        .route("/actions", post(actions::actions))
        .route("/send", post(send::send))
        .route("/outbox/{id}", delete(send::cancel))
        // Aliases: the web's own handlers (JSON in and out), reused as they are.
        .merge(draft_routes::router())
        .merge(upload_routes::router())
        .route("/contacts/suggest", get(compose::suggest_contacts))
        .route("/prefs.json", get(settings_routes::json))
        .route("/zero/tick", post(zero_routes::tick))
        .route("/events", get(routes::events))
        .route(
            "/device",
            axum::routing::put(device::put).delete(device::delete),
        )
        // Mobile v2 (`docs/plans/mobile2-plan.md`): WP-S3 owns `triage/**`, WP-S4 `manage/**`.
        .merge(triage::routes())
        .merge(manage::routes())
        .merge(zero::routes())
}

/// Routes without a session.
pub fn public_routes() -> Router<AppState> {
    Router::new()
        .route("/meta", get(meta))
        .route("/pair", axum::routing::post(pair::pair))
}

async fn meta() -> Json<Value> {
    Json(json!({
        "api": 1,
        "name": "kaihuman Mail",
        "build": super::build_id(),
        "demo": mock::is_mock(),
    }))
}
