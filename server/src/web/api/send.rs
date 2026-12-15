//! `POST /api/v1/send` and `DELETE /api/v1/outbox/{id}`: the web's send and undo-send, as JSON.
//! The after-send move follows `after` or else the `after_send` pref (replies only; a forward
//! keeps its thread). v2 fields (`docs/plans/mobile2-plan.md`, section 3): `forward`, `send_at`,
//! `after`, `project`, `resend_of`; each maps onto the web form field `POST /send` reads.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;

use super::conv::{ApiError, ApiResult};
use super::model::{SendIn, SendOut};
use crate::db::drafts;
use crate::db::outbox::UNDO_DELAY_SECS;
use crate::web::AppState;
use crate::web::compose::{SendForm, cancel_core, send_core};

pub async fn send(State(s): State<AppState>, Json(i): Json<SendIn>) -> ApiResult<Json<SendOut>> {
    if !matches!(i.mode.as_str(), "new" | "reply" | "reply_all" | "forward") {
        return Err(ApiError::bad(
            "bad_mode",
            "mode is new, reply, reply_all or forward",
        ));
    }
    if i.after
        .as_deref()
        .is_some_and(|a| !matches!(a, "stay" | "done" | "waiting"))
    {
        return Err(ApiError::bad("bad_after", "after is stay, done or waiting"));
    }
    if i.mode != "new"
        && i.thread
            .as_deref()
            .and_then(|t| t.parse::<i64>().ok())
            .is_none()
    {
        return Err(ApiError::bad(
            "bad_thread",
            "a reply or forward needs a thread id",
        ));
    }
    let after = s.db.call(|c| crate::db::prefs::load(c)).await?.after_send;
    let r = send_core(&s, SendForm::from_api(&i, &after)).await?;
    // Like the web composer after a successful /send: the server draft is done with.
    if let Some(key) = i.draft_key.as_deref().filter(|k| drafts::valid_key(k)) {
        let key = key.to_string();
        s.db.call(move |c| drafts::delete(c, &key)).await?;
        let _ = s.imap_tx.try_send(crate::imap::ImapCommand::Wake);
    }
    Ok(Json(SendOut {
        outbox_id: r.id,
        // A queued row can be cancelled until it goes: now + the undo delay, or the scheduled time.
        undo_until: if r.later {
            r.send_at
        } else {
            r.now + UNDO_DELAY_SECS
        },
        moved_to: r.moved_to.map(|c| c.as_str().to_string()),
        send_at: r.later.then_some(r.send_at),
    }))
}

pub async fn cancel(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    match cancel_core(&s, &id).await {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(e) if e.0 == StatusCode::CONFLICT => Err(ApiError(
            StatusCode::CONFLICT,
            "too_late",
            "too late to undo".into(),
        )),
        Err(e) => Err(e.into()),
    }
}
