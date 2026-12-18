//! Delete endpoints (docs/workflow-api.md, "Delete"): `POST /threads/{id}/trash` hides a
//! thread and schedules its move to Gmail's Trash; `POST /threads/{id}/untrash` undoes it
//! while the undo window is open.

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde::Serialize;

use super::error::{AppError, AppResult};
use super::{AppState, UiEvent, templates};
use crate::db::trash::Untrash;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/threads/{id}/trash", post(trash_thread))
        .route("/threads/{id}/untrash", post(untrash_thread))
}

#[derive(Serialize)]
struct TrashState {
    gm_thrid: i64,
    trashed: bool,
}

fn answer(h: &HeaderMap, gm_thrid: i64, trashed: bool, note: &str) -> Response {
    let json = h
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("application/json"));
    let mut r = if json {
        axum::Json(TrashState { gm_thrid, trashed }).into_response()
    } else {
        templates::note(note).into_response()
    };
    r.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    r
}

/// `POST /threads/:id/trash`: hide now, move to Gmail's Trash after the undo window.
pub async fn trash_thread(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    let me = super::routes::my_addrs(&s);
    if !s
        .db
        .call(move |c| crate::db::triage_log::trash(c, id, "key", &me))
        .await?
    {
        return Err(AppError::not_found("thread not found"));
    }
    crate::trash::schedule(&s, id);
    let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: id });
    let mut r = answer(&h, id, true, "Conversation deleted");
    // Zero plan F2: a delete that crossed a learning bar also carries the rule suggestion.
    let t = super::suggest_routes::trigger(&s, id).await;
    r.headers_mut().insert("hx-trigger", t);
    Ok(r)
}

/// `POST /threads/:id/untrash`: undo a delete still inside the undo window.
pub async fn untrash_thread(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    match super::workflow_routes::untrash_clearing(&s, id).await? {
        Untrash::Restored => {
            let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: id });
            Ok(answer(&h, id, false, "Delete undone"))
        }
        Untrash::Committed => Err(AppError(
            StatusCode::CONFLICT,
            "Already moved to Gmail's Trash; restore it from Trash in Gmail.".into(),
        )),
        Untrash::NotFound => Err(AppError::not_found("thread not found")),
    }
}
