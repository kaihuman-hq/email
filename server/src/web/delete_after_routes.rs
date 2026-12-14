//! "Delete in…" (docs/workflow-api.md, "Delete rules and Delete in…"): archive a thread and
//! label it `To be deleted` + `Delete/YYYY-MM-DD`; the daily job (`workflow::timers`) trashes
//! it once the date has come. `cancel=1` removes the labels again.

use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Form, Json, Router};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use super::AppState;
use super::error::{AppError, AppResult};
use super::workflow_routes::{notify, push_ops, queue_failed};
use crate::db::{Container, DbResult, now_unix, threads, workflow as wf};
use crate::imap::ImapCommand;
use crate::workflow::delete_after as da;
use crate::workflow::smart::Effects;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/threads/{id}/delete-after", post(one))
        .route("/threads/delete-after", post(bulk))
}

#[derive(Deserialize)]
pub struct OneForm {
    days: Option<u32>,
    #[serde(default)]
    cancel: String,
    restore: Option<String>,
}

#[derive(Deserialize)]
pub struct BulkForm {
    ids: String,
    days: Option<u32>,
    #[serde(default)]
    cancel: String,
    restore: Option<String>,
}

#[derive(Clone)]
pub(crate) enum Mode {
    Schedule(u32),
    Cancel(Option<Container>),
    /// Put back `Delete/<YYYY-MM-DD>` (+ `To be deleted`), container unchanged (API undo).
    Restore(String),
}

fn flag(v: &str) -> bool {
    matches!(v, "1" | "true" | "on")
}

fn mode(days: Option<u32>, cancel: &str, restore: Option<&str>) -> AppResult<Mode> {
    if flag(cancel) {
        let c = match restore.filter(|r| !r.is_empty()) {
            Some(r) => Some(r.parse().map_err(|_| AppError::bad("unknown container"))?),
            None => None,
        };
        return Ok(Mode::Cancel(c));
    }
    match days {
        Some(d) if (1..=3650).contains(&d) => Ok(Mode::Schedule(d)),
        _ => Err(AppError::bad("days must be 1 to 3650")),
    }
}

/// Apply to one thread; `Some(previous container)` when it exists.
fn run(
    conn: &Connection,
    id: i64,
    m: &Mode,
    ops: &mut Vec<wf::GmailOp>,
) -> DbResult<Option<String>> {
    let Some(t) = threads::get_thread(conn, id)? else {
        return Ok(None);
    };
    let eff = match m {
        Mode::Schedule(d) => Effects {
            delete_after: Some(*d),
            ..Default::default()
        },
        Mode::Restore(label) => {
            let have = wf::thread_labels(conn, id)?;
            Effects {
                add_labels: [da::TO_BE_DELETED, label.as_str()]
                    .into_iter()
                    .filter(|l| !have.iter().any(|h| h == l))
                    .map(str::to_string)
                    .collect(),
                remove_labels: have
                    .into_iter()
                    .filter(|l| l.starts_with(da::PREFIX) && l != label)
                    .collect(),
                ..Default::default()
            }
        }
        Mode::Cancel(restore) => Effects {
            remove_labels: wf::thread_labels(conn, id)?
                .into_iter()
                .filter(|l| da::is_schedule_label(l))
                .collect(),
            container: *restore,
            ..Default::default()
        },
    };
    if let Some(a) = wf::apply_effects(conn, id, &eff)? {
        ops.extend(a.ops);
    }
    Ok(Some(t.container))
}

/// Schedule, cancel or restore for `ids`, mirrored to Gmail; `(id, previous container)` of
/// the threads that exist.
pub(crate) async fn apply(s: &AppState, ids: Vec<i64>, m: Mode) -> AppResult<Vec<(i64, String)>> {
    let done =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let mut ops = Vec::new();
            let mut done = Vec::new();
            for id in ids {
                if let Some(prev) = run(&tx, id, &m, &mut ops)? {
                    done.push((id, prev));
                }
            }
            push_ops(&tx, wf::merge_ops(ops))?;
            tx.commit()?;
            Ok(done)
        })
        .await
        .map_err(queue_failed)?;
    let _ = s.imap_tx.try_send(ImapCommand::Wake);
    notify(s, &done.iter().map(|d| d.0).collect::<Vec<_>>());
    Ok(done)
}

fn date_of(m: &Mode) -> Option<(String, String)> {
    match m {
        Mode::Schedule(d) => {
            let label = da::label_for(now_unix(), *d);
            Some((label.trim_start_matches(da::PREFIX).to_string(), label))
        }
        Mode::Cancel(_) | Mode::Restore(_) => None,
    }
}

#[derive(Serialize)]
struct OneOut {
    prev: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
}

async fn one(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Form(f): Form<OneForm>,
) -> AppResult<Response> {
    let m = mode(f.days, &f.cancel, f.restore.as_deref())?;
    let done = apply(&s, vec![id], m.clone()).await?;
    let (_, prev) = done
        .into_iter()
        .next()
        .ok_or_else(|| AppError::not_found("thread not found"))?;
    let d = date_of(&m);
    Ok(Json(OneOut {
        prev,
        date: d.as_ref().map(|d| d.0.clone()),
        label: d.map(|d| d.1),
    })
    .into_response())
}

#[derive(Serialize)]
struct BulkOut {
    threads: usize,
    changed: Vec<i64>,
    prev: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    date: Option<String>,
}

async fn bulk(State(s): State<AppState>, Form(f): Form<BulkForm>) -> AppResult<Response> {
    let m = mode(f.days, &f.cancel, f.restore.as_deref())?;
    let ids: Vec<i64> = f
        .ids
        .split(',')
        .filter_map(|p| p.trim().parse().ok())
        .collect();
    if ids.is_empty() {
        return Err(AppError::bad("ids is empty"));
    }
    let done = apply(&s, ids, m.clone()).await?;
    Ok(Json(BulkOut {
        threads: done.len(),
        changed: done.iter().map(|d| d.0).collect(),
        prev: done.into_iter().map(|(i, p)| (i.to_string(), p)).collect(),
        date: date_of(&m).map(|d| d.0),
    })
    .into_response())
}
