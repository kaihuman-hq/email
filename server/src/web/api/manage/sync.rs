//! WP-S4 `sync` routes (`docs/plans/mobile2-plan.md`, section 3): retry or drop one parked
//! Gmail change.

use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, post};

use super::super::conv::{ApiError, ApiResult};
use crate::web::AppState;
use crate::web::sync_routes::act_core;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/sync/problems/{id}/retry", post(retry))
        .route("/sync/problems/{id}", delete(drop_row))
}

fn id(raw: &str) -> ApiResult<i64> {
    raw.parse().map_err(|_| ApiError::bad("bad_id", "bad id"))
}

async fn retry(State(s): State<AppState>, Path(raw): Path<String>) -> ApiResult<StatusCode> {
    act_core(&s, Some(id(&raw)?), true).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn drop_row(State(s): State<AppState>, Path(raw): Path<String>) -> ApiResult<StatusCode> {
    act_core(&s, Some(id(&raw)?), false).await?;
    Ok(StatusCode::NO_CONTENT)
}
