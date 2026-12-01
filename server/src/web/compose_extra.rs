//! Compose extras: send later (scheduled outbox rows), snippets, one-click unsubscribe
//! (docs/workflow-api.md, "Compose extras and unsubscribe").

use axum::Form;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use serde::Deserialize;
use serde::Serialize;

use super::AppState;
use super::compose_extra_templates as tpl;
use super::error::{AppError, AppResult};
use crate::db::now_unix;
use crate::db::outbox::{self, OutboxRow, UNDO_DELAY_SECS};
use crate::db::snippets;
use crate::sender::OutgoingEmail;

/// Furthest a message may be scheduled ahead.
pub const MAX_SCHEDULE_SECS: i64 = 365 * 86_400;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/outbox/scheduled", get(scheduled))
        .route("/outbox/{id}/send-now", post(send_now))
        .route("/snippets", get(snippet_list).post(snippet_save))
        .route("/snippets/{name}", delete(snippet_delete))
}

/// Form field that may be left empty (`send_at=`): empty → `None`.
pub fn empty_as_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    let s = String::deserialize(d)?;
    match s.trim() {
        "" => Ok(None),
        t => t.parse().map(Some).map_err(serde::de::Error::custom),
    }
}

/// When to send: `(send_at, scheduled)`. A requested time within the Undo window (or none)
/// means the normal undo-send delay; a later one is a scheduled send, at most a year ahead.
pub fn plan_send_at(requested: Option<i64>, now: i64) -> Result<(i64, bool), AppError> {
    match requested {
        Some(t) if t > now + MAX_SCHEDULE_SECS => Err(AppError::bad("send time is too far ahead")),
        Some(t) if t > now + UNDO_DELAY_SECS => Ok((t, true)),
        _ => Ok((now + UNDO_DELAY_SECS, false)),
    }
}

#[derive(Serialize)]
pub struct ScheduledRow {
    pub id: String,
    pub to: Vec<String>,
    pub subject: String,
    pub send_at: i64,
}

impl ScheduledRow {
    fn from_outbox(r: &OutboxRow) -> Self {
        let m: OutgoingEmail = serde_json::from_str(&r.payload_json).unwrap_or_default();
        Self {
            id: r.id.clone(),
            to: m.to,
            subject: m.subject,
            send_at: r.send_at,
        }
    }
}

pub fn wants_json(h: &HeaderMap) -> bool {
    h.get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("application/json"))
}

async fn rows(s: &AppState) -> AppResult<Vec<ScheduledRow>> {
    let list = s.db.call(|c| outbox::list_scheduled(c, now_unix())).await?;
    Ok(list.iter().map(ScheduledRow::from_outbox).collect())
}

/// `GET /outbox/scheduled`: queued messages waiting beyond the Undo window.
async fn scheduled(State(s): State<AppState>, h: HeaderMap) -> AppResult<Response> {
    let list = rows(&s).await?;
    if wants_json(&h) {
        return Ok(axum::Json(list).into_response());
    }
    Ok(tpl::scheduled_page(&list, now_unix()).into_response())
}

/// `POST /outbox/{id}/send-now`: due immediately; answers with the refreshed list.
async fn send_now(
    State(s): State<AppState>,
    Path(id): Path<String>,
    h: HeaderMap,
) -> AppResult<Response> {
    let ok =
        s.db.call(move |c| outbox::send_now(c, &id, now_unix()))
            .await?;
    if !ok {
        return Err(AppError::not_found("scheduled message not found"));
    }
    let mut r = if wants_json(&h) {
        axum::Json(serde_json::json!({"sent": true})).into_response()
    } else {
        let list = rows(&s).await?;
        tpl::scheduled_page(&list, now_unix()).into_response()
    };
    r.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    Ok(r)
}

// ── Snippets ─────────────────────────────────────────────────────────────────

async fn snippet_response(s: &AppState, h: &HeaderMap, changed: bool) -> AppResult<Response> {
    let list = s.db.call(|c| snippets::list(c)).await?;
    let mut r = if wants_json(h) {
        axum::Json(&list).into_response()
    } else {
        tpl::snippets_page(&list).into_response()
    };
    if changed {
        r.headers_mut()
            .insert("hx-trigger", HeaderValue::from_static("snippets-changed"));
    }
    Ok(r)
}

/// `GET /snippets`: the management page, or `[{"name","body"}]` as JSON.
async fn snippet_list(State(s): State<AppState>, h: HeaderMap) -> AppResult<Response> {
    snippet_response(&s, &h, false).await
}

#[derive(Deserialize)]
struct SnippetForm {
    name: String,
    body: String,
}

/// `POST /snippets` (`name`, `body`): create or replace.
async fn snippet_save(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<SnippetForm>,
) -> AppResult<Response> {
    let name = snippets::valid_name(&f.name).map_err(AppError::bad)?;
    snippets::valid_body(&f.body).map_err(AppError::bad)?;
    let body = f.body;
    s.db.call(move |c| snippets::upsert(c, &name, &body, now_unix()))
        .await?;
    snippet_response(&s, &h, true).await
}

/// `DELETE /snippets/{name}`.
async fn snippet_delete(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(name): Path<String>,
) -> AppResult<Response> {
    if !s.db.call(move |c| snippets::delete(c, &name)).await? {
        return Err(AppError::not_found("snippet not found"));
    }
    snippet_response(&s, &h, true).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_send_at_windows() {
        let now = 1_000;
        assert_eq!(
            plan_send_at(None, now).unwrap(),
            (now + UNDO_DELAY_SECS, false)
        );
        assert_eq!(
            plan_send_at(Some(now - 5), now).unwrap(),
            (now + UNDO_DELAY_SECS, false)
        );
        assert_eq!(
            plan_send_at(Some(now + UNDO_DELAY_SECS), now).unwrap(),
            (now + UNDO_DELAY_SECS, false)
        );
        assert_eq!(
            plan_send_at(Some(now + 3_600), now).unwrap(),
            (now + 3_600, true)
        );
        assert!(plan_send_at(Some(now + MAX_SCHEDULE_SECS), now).is_ok());
        assert!(plan_send_at(Some(now + MAX_SCHEDULE_SECS + 1), now).is_err());
    }
}
