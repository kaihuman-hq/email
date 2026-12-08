//! Per-thread actions behind the selection bar (docs/workflow-api.md, "Bulk actions"):
//! `POST /threads/{id}/read` (`value=true|false`) and `POST /threads/{id}/spam` (report
//! spam: hidden at once, moved to Gmail's Spam after the undo window; undo is
//! `POST /threads/{id}/untrash`). The UI sends one request per picked thread.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Form, Router};
use serde::Serialize;

use super::error::{AppError, AppResult};
use super::workflow_routes::{push_ops, queue_failed};
use super::{AppState, UiEvent, templates};
use crate::db::workflow::GmailOp;
use crate::db::{read_state, threads, trash};
use crate::imap::{ImapCommand, MoveDest};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/threads/{id}/read", post(set_read))
        .route("/threads/{id}/spam", post(report_spam))
}

fn wants_json(h: &HeaderMap) -> bool {
    h.get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("application/json"))
}

fn changed(mut r: Response) -> Response {
    r.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    r
}

#[derive(Serialize)]
struct ReadState {
    gm_thrid: i64,
    read: bool,
    /// IMAP UIDs whose `\Seen` flag changed.
    changed: Vec<u32>,
}

/// `POST /threads/:id/read`: `value=true` marks every message read (`+FLAGS \Seen`),
/// `value=false` the newest message unread (`-FLAGS \Seen`), or exactly the messages
/// given as repeated `uid` (undo of a mark read, from its JSON `changed`).
pub async fn set_read(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let value = f.iter().find(|(k, _)| k == "value").map_or("", |(_, v)| v);
    let only: Vec<u32> = f
        .iter()
        .filter(|(k, _)| k == "uid")
        .map(|(_, v)| {
            v.parse()
                .map_err(|_| AppError::bad(format!("bad uid `{v}`")))
        })
        .collect::<AppResult<_>>()?;
    let read = match value.trim() {
        "true" | "1" => true,
        "false" | "0" => false,
        x => return Err(AppError::bad(format!("bad value `{x}`"))),
    };
    // The `\\Seen` row is stored in the same transaction: a failed insert changes nothing.
    let uids =
        s.db.call(move |c| {
            if threads::get_thread(c, id)?.is_none() {
                return Ok(None);
            }
            let tx = c.transaction()?;
            let uids = if read {
                threads::mark_thread_read(&tx, id)?
            } else if !only.is_empty() {
                read_state::mark_uids_unread(&tx, id, &only)?
            } else {
                match read_state::mark_thread_unread(&tx, id)? {
                    Some(u) => u,
                    None => return Ok(None),
                }
            };
            if !uids.is_empty() {
                let seen = vec!["\\Seen".to_string()];
                let (add, remove) = if read {
                    (seen, Vec::new())
                } else {
                    (Vec::new(), seen)
                };
                push_ops(
                    &tx,
                    vec![GmailOp::Flags {
                        uids: uids.clone(),
                        add,
                        remove,
                    }],
                )?;
            }
            tx.commit()?;
            Ok(Some(uids))
        })
        .await
        .map_err(queue_failed)?
        .ok_or_else(|| AppError::not_found("thread not found"))?;
    if !uids.is_empty() {
        let _ = s.imap_tx.try_send(ImapCommand::Wake);
    }
    let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: id });
    let r = if wants_json(&h) {
        axum::Json(ReadState {
            gm_thrid: id,
            read,
            changed: uids,
        })
        .into_response()
    } else {
        templates::note(if read { "Marked read" } else { "Marked unread" }).into_response()
    };
    Ok(changed(r))
}

#[derive(Serialize)]
struct SpamState {
    gm_thrid: i64,
    spam: bool,
}

/// `POST /threads/:id/spam`: hide now, move to Gmail's Spam after the undo window.
pub async fn report_spam(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    if !s
        .db
        .call(move |c| trash::trash_to(c, id, MoveDest::Junk))
        .await?
    {
        return Err(AppError::not_found("thread not found"));
    }
    crate::trash::schedule(&s, id);
    let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: id });
    let r = if wants_json(&h) {
        axum::Json(SpamState {
            gm_thrid: id,
            spam: true,
        })
        .into_response()
    } else {
        templates::note("Reported as spam").into_response()
    };
    Ok(changed(r))
}
