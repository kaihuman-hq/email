//! WP-S4 `prefs` route (`docs/plans/mobile2-plan.md`, section 3): `PUT /prefs` with a short
//! allow-list; anything else (`keymap` included) is `400 bad_pref`.

use axum::extract::State;
use axum::routing::put;
use axum::{Json, Router};
use serde_json::{Map, Value};

use super::super::conv::{ApiError, ApiResult};
use crate::db::prefs::Prefs;
use crate::web::AppState;
use crate::web::settings_routes::save_core;

/// Names the phone may set.
const ALLOWED: &[&str] = &[
    "after_send",
    "start",
    "undo_seconds",
    "theme",
    // Inbox zero (zero plan F4 / F7).
    "feed_expire_days",
    "records_expire_days",
    "sweep_at",
    "tzo",
];

pub fn routes() -> Router<AppState> {
    Router::new().route("/prefs", put(update))
}

async fn update(
    State(s): State<AppState>,
    Json(mut body): Json<Map<String, Value>>,
) -> ApiResult<Json<Prefs>> {
    if let Some(k) = body.keys().find(|k| !ALLOWED.contains(&k.as_str())) {
        return Err(ApiError::bad(
            "bad_pref",
            format!("`{k}` cannot be set here"),
        ));
    }
    // The server has no stored `undo_seconds` (the Undo window is fixed): a whole number is
    // accepted and has no effect, so the phone can keep its own countdown.
    if let Some(v) = body.remove("undo_seconds")
        && !v.is_u64()
    {
        return Err(ApiError::bad("bad_pref", "invalid value for undo_seconds"));
    }
    save_core(&s, body).await.map(Json).map_err(|e| match e.0 {
        axum::http::StatusCode::BAD_REQUEST => ApiError::bad("bad_pref", e.1),
        _ => e.into(),
    })
}
