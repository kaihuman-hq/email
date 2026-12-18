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
use crate::db::outbox_attachments;
use crate::db::snippets;
use crate::db::{Container, threads};
use crate::sender::OutgoingEmail;
use crate::unsubscribe::{self, Method};
use axum::http::StatusCode;

/// Furthest a message may be scheduled ahead.
pub const MAX_SCHEDULE_SECS: i64 = 365 * 86_400;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/outbox/scheduled", get(scheduled))
        .route("/outbox/{id}/send-now", post(send_now))
        .route("/outbox/{id}/failed", delete(discard_failed))
        .route("/snippets", get(snippet_list).post(snippet_save))
        .route("/snippets/{name}", delete(snippet_delete))
        .route("/threads/{id}/unsubscribe", get(unsub_get).post(unsub_post))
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
    pub(crate) fn from_outbox(r: &OutboxRow) -> Self {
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

pub(crate) async fn rows(s: &AppState) -> AppResult<Vec<ScheduledRow>> {
    let list = s.db.call(|c| outbox::list_scheduled(c, now_unix())).await?;
    Ok(list.iter().map(ScheduledRow::from_outbox).collect())
}

/// A send that gave up, with the provider's last error; or (`not_filed`) a delivered mail
/// whose copy in Gmail's Sent gave up (v21 WP-E).
pub struct FailedRow {
    pub row: ScheduledRow,
    pub error: String,
    pub not_filed: bool,
    /// Names of the files the row still holds.
    pub files: Vec<String>,
}

pub(crate) async fn failed_rows(s: &AppState) -> AppResult<Vec<FailedRow>> {
    s.db.call(|c| {
        let failed = outbox::list_failed(c)?.into_iter().map(|r| (r, false));
        let not_filed = outbox::list_not_filed(c)?.into_iter().map(|r| (r, true));
        failed
            .chain(not_filed)
            .map(|(r, not_filed)| {
                Ok(FailedRow {
                    row: ScheduledRow::from_outbox(&r),
                    error: r.last_error.clone().unwrap_or_default(),
                    not_filed,
                    files: outbox_attachments::names(c, &r.id)?,
                })
            })
            .collect()
    })
    .await
    .map_err(Into::into)
}

/// The Scheduled page (scheduled + failed rows), as `GET /outbox/scheduled` renders it.
pub async fn scheduled_markup(s: &AppState) -> AppResult<maud::Markup> {
    let list = rows(s).await?;
    let failed = failed_rows(s).await?;
    Ok(tpl::scheduled_page(&list, &failed, now_unix()))
}

/// `GET /outbox/scheduled`: queued messages waiting beyond the Undo window, plus failed sends.
async fn scheduled(State(s): State<AppState>, h: HeaderMap) -> AppResult<Response> {
    let list = rows(&s).await?;
    if wants_json(&h) {
        return Ok(axum::Json(list).into_response());
    }
    let failed = failed_rows(&s).await?;
    Ok(tpl::scheduled_page(&list, &failed, now_unix()).into_response())
}

/// Drop a failed send and undo its after-send move (shared with `/api/v1`).
pub(crate) async fn discard_failed_core(s: &AppState, id: String) -> AppResult<()> {
    let moved =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            if !outbox::discard_failed(&tx, &id)? {
                return Ok(None);
            }
            let moved = super::compose::undo_after_send(&tx, &id)?;
            tx.commit()?;
            Ok(Some(moved))
        })
        .await?;
    let Some(moved) = moved else {
        return Err(AppError::not_found("failed message not found"));
    };
    if let Some(t) = moved {
        let _ = s.imap_tx.try_send(crate::imap::ImapCommand::Wake);
        let _ = s
            .ui_tx
            .send(crate::web::UiEvent::ThreadUpdated { gm_thrid: t });
    }
    Ok(())
}

/// `DELETE /outbox/{id}/failed`: drop a failed send; answers with the refreshed page.
async fn discard_failed(
    State(s): State<AppState>,
    Path(id): Path<String>,
    h: HeaderMap,
) -> AppResult<Response> {
    discard_failed_core(&s, id).await?;
    let mut r = if wants_json(&h) {
        axum::Json(serde_json::json!({"discarded": true})).into_response()
    } else {
        let list = rows(&s).await?;
        let failed = failed_rows(&s).await?;
        tpl::scheduled_page(&list, &failed, now_unix()).into_response()
    };
    r.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    Ok(r)
}

/// Make a scheduled row due now (shared with `/api/v1`).
pub(crate) async fn send_now_core(s: &AppState, id: String) -> AppResult<()> {
    let ok =
        s.db.call(move |c| outbox::send_now(c, &id, now_unix()))
            .await?;
    if !ok {
        return Err(AppError::not_found("scheduled message not found"));
    }
    Ok(())
}

/// `POST /outbox/{id}/send-now`: due immediately; answers with the refreshed list.
async fn send_now(
    State(s): State<AppState>,
    Path(id): Path<String>,
    h: HeaderMap,
) -> AppResult<Response> {
    send_now_core(&s, id).await?;
    let mut r = if wants_json(&h) {
        axum::Json(serde_json::json!({"sent": true})).into_response()
    } else {
        let list = rows(&s).await?;
        let failed = failed_rows(&s).await?;
        tpl::scheduled_page(&list, &failed, now_unix()).into_response()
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

// ── Unsubscribe ──────────────────────────────────────────────────────────────

async fn method_of(s: &AppState, id: i64) -> AppResult<Option<Method>> {
    let cfg = s.cfg.clone();
    Ok(s.db
        .call(move |c| unsubscribe::for_thread(c, &cfg, id))
        .await?)
}

/// `GET /threads/{id}/unsubscribe`: the button, or nothing when the newest message from
/// someone else offers no usable `List-Unsubscribe`. JSON: `{"method": "one_click" | "mailto" | "link" | null}`.
async fn unsub_get(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    h: HeaderMap,
) -> AppResult<Response> {
    let m = method_of(&s, id).await?;
    if wants_json(&h) {
        return Ok(axum::Json(
            m.as_ref()
                .map_or_else(|| serde_json::json!({"method": null}), Method::details),
        )
        .into_response());
    }
    Ok(match m {
        Some(_) => tpl::unsubscribe_button(id).into_response(),
        None => maud::html! {}.into_response(),
    })
}

/// Unsubscribe for a thread (one-click POST, mailto queued, link handed back) and move it to
/// Done. Returns the method used and the URL for a link (shared with `/api/v1`).
pub(crate) async fn unsub_core(s: &AppState, id: i64) -> AppResult<(Method, Option<String>)> {
    let r = unsub_send(s, id).await?;
    super::routes::apply_container(s, id, Container::Done).await?;
    Ok(r)
}

/// The unsubscribe of [`unsub_core`] without the move (Sweep trashes the threads after it).
pub(crate) async fn unsub_send(s: &AppState, id: i64) -> AppResult<(Method, Option<String>)> {
    let msgs = s
        .db
        .call(move |c| Ok(threads::get_thread(c, id)?.map(|_| threads::thread_messages(c, id))))
        .await?
        .ok_or_else(|| AppError::not_found("thread not found"))??;
    let method = method_of(s, id)
        .await?
        .ok_or_else(|| AppError::bad("no unsubscribe link in this conversation"))?;
    let mut url = None;
    match &method {
        Method::OneClick { url: u } => {
            let req = unsubscribe::one_click_request(u).map_err(AppError::bad)?;
            match unsubscribe::post_one_click(&req).await {
                Ok(st) if (200..300).contains(&st) => {}
                Ok(st) => {
                    return Err(AppError(
                        StatusCode::BAD_GATEWAY,
                        format!("the sender answered {st}"),
                    ));
                }
                Err(e) => return Err(AppError(StatusCode::BAD_GATEWAY, e)),
            }
        }
        Method::Mailto { to, subject, body } => {
            let from = super::compose::reply_identity(s, &msgs);
            let ident = s
                .cfg
                .identity(&from)
                .or_else(|| s.cfg.default_identity())
                .cloned()
                .ok_or_else(|| AppError::bad("no sending identity configured"))?;
            let email = OutgoingEmail {
                from: ident.email.clone(),
                from_name: ident.name.clone(),
                to: vec![to.clone()],
                subject: subject.clone(),
                text: body.clone(),
                message_id: crate::sender::generate_message_id(&ident.email),
                ..Default::default()
            };
            let payload =
                serde_json::to_string(&email).map_err(|e| AppError::bad(e.to_string()))?;
            let from = ident.email;
            s.db.call(move |c| outbox::enqueue(c, &from, &payload, now_unix() + UNDO_DELAY_SECS))
                .await?;
        }
        Method::Link { url: u } => url = Some(u.clone()),
    }
    Ok((method, url))
}

/// `POST /threads/{id}/unsubscribe`: one-click → POST to the sender, mailto → queue the mail,
/// link → hand the URL back for the browser. Then the thread moves to Done.
async fn unsub_post(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    h: HeaderMap,
) -> AppResult<Response> {
    let (method, url) = unsub_core(&s, id).await?;
    let mut r = if wants_json(&h) {
        axum::Json(serde_json::json!({"method": method.kind(), "url": url})).into_response()
    } else {
        tpl::unsubscribed(method.kind(), url.as_deref()).into_response()
    };
    r.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    Ok(r)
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
