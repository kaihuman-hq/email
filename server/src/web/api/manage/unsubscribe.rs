//! WP-S4 `unsubscribe` route (`docs/plans/mobile2-plan.md`, section 3).

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};

use super::super::conv::ApiResult;
use super::model::UnsubscribeOut;
use crate::unsubscribe::Method;
use crate::web::AppState;
use crate::web::compose_extra::unsub_core;

pub fn routes() -> Router<AppState> {
    Router::new().route("/threads/{id}/unsubscribe", post(unsubscribe))
}

async fn unsubscribe(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<UnsubscribeOut>> {
    let (method, url) = unsub_core(&s, id).await?;
    Ok(Json(UnsubscribeOut {
        method: match method {
            Method::OneClick { .. } => "post",
            Method::Mailto { .. } => "mailto",
            Method::Link { .. } => "link",
        }
        .into(),
        url,
        moved_to: "done".into(),
    }))
}
