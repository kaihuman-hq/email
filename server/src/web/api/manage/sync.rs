//! WP-S4 `sync` routes (`docs/plans/mobile2-plan.md`, section 3): list the parked Gmail
//! changes (Today's Problems card), retry or drop one.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};

use super::super::conv::{ApiError, ApiResult};
use super::model::{SyncProblem, SyncProblems};
use crate::web::AppState;
use crate::web::sync_routes::{act_core, load};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/sync/problems", get(list))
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

async fn list(State(s): State<AppState>) -> ApiResult<Json<SyncProblems>> {
    let items = load(&s)
        .await?
        .problems
        .into_iter()
        .map(|p| SyncProblem {
            id: p.id.to_string(),
            thread: p.gm_thrid.map(|t| t.to_string()),
            subject: p.subject,
            kind: p.kind.into(),
            add: p.add,
            remove: p.remove,
            tries: p.tries,
            error: p.last_error.filter(|e| !e.is_empty()),
            at: p.created_at,
        })
        .collect();
    Ok(Json(SyncProblems { items }))
}
