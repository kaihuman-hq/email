//! Mobile JSON API under `/api/v1` (plan: `docs/plans/mobile-plan.md`, section 3).
//!
//! `router()` is merged into `web::limited_routes`; `public_routes()` is the part that needs no
//! session (WP-S2 exempts it from auth and adds `/pair`). Other work packages add one
//! `.merge(..)` / `.route(..)` line each in `router()` / `public_routes()`.

use axum::{Json, Router, routing::get};
use serde_json::{Value, json};

use super::AppState;

mod device;
mod pair;

/// Routes that need a session (cookie, or Bearer once WP-S2 lands).
pub fn router() -> Router<AppState> {
    Router::new().nest("/api/v1", private_routes().merge(public_routes()))
}

fn private_routes() -> Router<AppState> {
    Router::new().route(
        "/device",
        axum::routing::put(device::put).delete(device::delete),
    )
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
        "demo": false,
    }))
}
