//! Thread state endpoints (docs/workflow-api.md, "Thread state"): snooze, follow-up
//! reminders, mute, set aside. SQLite first, then the mirroring Gmail ops are queued.
//! Times are absolute unix seconds: the browser turns "tomorrow 8:00" into one.

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;

use super::error::{AppError, AppResult};
use super::routes::{my_addrs, row_meta};
use super::workflow_routes::{bool_field, changed, notify, queue_ops, reply};
use super::{AppState, state_templates as tpl, templates};
use crate::db::thread_state::{self, ThreadState};
use crate::db::workflow::{GmailOp, merge_ops};
use crate::db::{DbResult, now_unix, threads};

const PAGE: i64 = 200;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/threads/{id}/state", get(state))
        .route("/threads/{id}/snooze", post(snooze))
        .route("/threads/{id}/unsnooze", post(unsnooze))
        .route("/threads/{id}/remind", post(remind))
        .route("/threads/{id}/mute", post(mute))
        .route("/threads/{id}/pin", post(pin))
        .route("/threads/{id}/todo", post(todo))
        .route("/view/todos", get(todos_view))
        .route("/view/set-aside", get(set_aside_view))
        .route("/view/snoozed", get(snoozed_view))
}

fn load(c: &rusqlite::Connection, id: i64) -> DbResult<Option<ThreadState>> {
    thread_state::get(c, id)
}

fn chips_of(id: i64, st: &ThreadState) -> maud::Markup {
    tpl::chips(id, st)
}

/// `GET /threads/:id/state`: the thread's state chips (empty when nothing is set).
async fn state(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    let st =
        s.db.call(move |c| load(c, id))
            .await?
            .ok_or_else(|| AppError::not_found("thread not found"))?;
    Ok(reply(&h, &st, |st| chips_of(id, st)))
}

/// Queue the ops, notify the UI and answer with the thread's state.
async fn finish(
    s: &AppState,
    h: &HeaderMap,
    id: i64,
    ops: Option<Vec<GmailOp>>,
) -> AppResult<Response> {
    let ops = ops.ok_or_else(|| AppError::not_found("thread not found"))?;
    queue_ops(s, merge_ops(ops)).await?;
    notify(s, &[id]);
    let st =
        s.db.call(move |c| load(c, id))
            .await?
            .ok_or_else(|| AppError::not_found("thread not found"))?;
    Ok(changed(h, &st, |st| chips_of(id, st)))
}

#[derive(Deserialize)]
struct SnoozeForm {
    /// Wake time, unix seconds; `0` clears the snooze.
    until: i64,
}

/// `POST /threads/:id/snooze` (`until`): out of the way until then.
async fn snooze(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<SnoozeForm>,
) -> AppResult<Response> {
    if f.until < 0 {
        return Err(AppError::bad("`until` must be a unix time"));
    }
    let now = now_unix();
    if f.until != 0 && f.until <= now {
        return Err(AppError::bad("`until` must be in the future"));
    }
    let until = f.until;
    let ops =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let ops = if until == 0 {
                thread_state::wake(&tx, id, false)?
            } else {
                thread_state::snooze(&tx, id, until)?
            };
            tx.commit()?;
            Ok(ops)
        })
        .await?;
    finish(&s, &h, id, ops).await
}

/// `POST /threads/:id/unsnooze`: wake it now (back to where it was, not flagged).
async fn unsnooze(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    let ops =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let ops = thread_state::wake(&tx, id, false)?;
            tx.commit()?;
            Ok(ops)
        })
        .await?;
    finish(&s, &h, id, ops).await
}

#[derive(Deserialize)]
struct RemindForm {
    /// Reminder time, unix seconds; `0` clears it.
    at: i64,
}

/// `POST /threads/:id/remind` (`at`): come back to the thread then unless someone replied.
async fn remind(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<RemindForm>,
) -> AppResult<Response> {
    let now = now_unix();
    if f.at < 0 || (f.at != 0 && f.at <= now) {
        return Err(AppError::bad("`at` must be 0 or a time in the future"));
    }
    let at = f.at;
    let found =
        s.db.call(move |c| thread_state::set_reminder(c, id, at, now))
            .await?;
    finish(&s, &h, id, found.then(Vec::new)).await
}

#[derive(Deserialize)]
struct ValueForm {
    value: String,
}

/// `POST /threads/:id/mute` (`value=true|false`): archive and silence future mail.
async fn mute(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<ValueForm>,
) -> AppResult<Response> {
    let on = bool_field(&f.value)?;
    let ops =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let ops = thread_state::set_muted(&tx, id, on)?;
            tx.commit()?;
            Ok(ops)
        })
        .await?;
    finish(&s, &h, id, ops).await
}

/// `POST /threads/:id/pin` (`value=true|false`): set aside (starred in Gmail) or put back.
async fn pin(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<ValueForm>,
) -> AppResult<Response> {
    let on = bool_field(&f.value)?;
    let ops =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let ops = thread_state::set_pinned(&tx, id, on)?;
            tx.commit()?;
            Ok(ops)
        })
        .await?;
    finish(&s, &h, id, ops).await
}

/// `POST /threads/:id/todo` (`value=true|false`): keep as a to-do (out of the lists, label
/// `To do`) or put back where it was.
async fn todo(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<ValueForm>,
) -> AppResult<Response> {
    let on = bool_field(&f.value)?;
    let ops =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let ops = thread_state::set_todo(&tx, id, on)?;
            tx.commit()?;
            Ok(ops)
        })
        .await?;
    finish(&s, &h, id, ops).await
}

/// Rows (thread + list meta) for a view.
async fn rows(
    s: &AppState,
    load: impl FnOnce(&rusqlite::Connection) -> DbResult<Vec<threads::ThreadRow>> + Send + 'static,
) -> AppResult<Vec<(threads::ThreadRow, templates::RowMeta)>> {
    let me = my_addrs(s);
    Ok(s.db
        .call(move |c| {
            load(c)?
                .into_iter()
                .map(|t| {
                    let m = row_meta(c, &me, t.gm_thrid)?;
                    Ok((t, m))
                })
                .collect::<DbResult<Vec<_>>>()
        })
        .await?)
}

/// `GET /view/snoozed`: snoozed threads, soonest wake first.
async fn snoozed_view(State(s): State<AppState>) -> AppResult<maud::Markup> {
    let list = rows(&s, |c| thread_state::snoozed_threads(c, PAGE)).await?;
    Ok(templates::state_list(
        "snoozed",
        "Snoozed",
        tpl::snoozed_blurb(),
        &list,
        (
            "clock",
            "Nothing snoozed",
            "Press h on a conversation to bring it back later.",
        ),
    ))
}

/// `GET /view/set-aside`: pinned threads from every container, newest first.
async fn set_aside_view(State(s): State<AppState>) -> AppResult<maud::Markup> {
    let list = rows(&s, |c| thread_state::pinned_threads(c, PAGE)).await?;
    Ok(templates::state_list(
        "set-aside",
        "Set aside",
        tpl::set_aside_blurb(),
        &list,
        (
            "flag",
            "Nothing set aside",
            "Press s on a conversation to keep it within reach.",
        ),
    ))
}

/// `GET /view/todos`: threads with the `To do` label, newest first. Rows carry
/// `data-container="todo"`, so Done completes and Waiting / Move leave the list.
async fn todos_view(State(s): State<AppState>) -> AppResult<maud::Markup> {
    let mut list = rows(&s, |c| thread_state::todo_threads(c, PAGE)).await?;
    for (t, _) in &mut list {
        t.container = "todo".into();
    }
    Ok(templates::state_list(
        "todos",
        "To do",
        tpl::todo_blurb(),
        &list,
        (
            "todo",
            "Nothing to do",
            "Press t on a conversation to keep it as a to-do.",
        ),
    ))
}
