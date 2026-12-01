//! The Dev view (docs/workflow-api.md): developer notifications in one place.
//! `GET /dev` lists dev threads that are not in `done`, stacked per repo / package, with
//! needs-you stacks first; `POST /threads/{id}/dev` moves a thread there by hand.

use std::collections::HashSet;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Serialize;

use super::error::{AppError, AppResult};
use super::routes::{my_addrs, row_meta};
use super::workflow_routes::{BulkResult, apply_bulk, changed, wants_json};
use super::workflow_templates as tpl;
use super::{AppState, templates};
use crate::db::workflow::{self as wf, GroupSummary, ThreadInfo};
use crate::workflow::smart::Effects;

const PAGE: i64 = 200;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/dev", get(dev))
        .route("/threads/{id}/dev", post(move_to_dev))
}

/// JSON of `GET /dev`: stacks (needs-you first) and threads (needs-you first, then newest).
#[derive(Debug, Serialize)]
pub struct DevView {
    pub stacks: Vec<GroupSummary>,
    pub threads: Vec<ThreadInfo>,
}

/// Rows for the HTML list: a stack that holds a needs-you thread moves up as a whole,
/// then newest first (the list stacks rows by key at their newest member).
pub fn stack_priority(mut v: Vec<ThreadInfo>) -> Vec<ThreadInfo> {
    let hot: HashSet<String> = v
        .iter()
        .filter(|t| t.needs_action)
        .filter_map(|t| t.group.as_ref().map(|g| g.key.clone()))
        .collect();
    let is_hot =
        |t: &ThreadInfo| t.needs_action || t.group.as_ref().is_some_and(|g| hot.contains(&g.key));
    v.sort_by_key(|t| (!is_hot(t), std::cmp::Reverse(t.thread.last_message_at)));
    v
}

fn enabled(s: &AppState) -> AppResult<()> {
    if s.cfg.dev.enabled {
        Ok(())
    } else {
        Err(AppError::not_found("the Dev view is disabled"))
    }
}

/// `GET /dev`.
pub async fn dev(State(s): State<AppState>, h: HeaderMap) -> AppResult<Response> {
    enabled(&s)?;
    if wants_json(&h) {
        let view =
            s.db.call(|c| {
                Ok(DevView {
                    stacks: wf::dev_stacks(c)?,
                    threads: wf::dev_threads(c, PAGE)?,
                })
            })
            .await?;
        return Ok(axum::Json(view).into_response());
    }
    let me = my_addrs(&s);
    let rows =
        s.db.call(move |c| {
            stack_priority(wf::dev_threads(c, PAGE)?)
                .into_iter()
                .map(|i| {
                    let m = row_meta(c, &me, i.thread.gm_thrid)?;
                    Ok((i.thread, m))
                })
                .collect::<crate::db::DbResult<Vec<_>>>()
        })
        .await?;
    Ok(templates::dev_list(&rows).into_response())
}

/// `POST /threads/:id/dev`: move a thread to Dev (manual flag + Gmail label `[dev] label`).
pub async fn move_to_dev(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    enabled(&s)?;
    let eff = Effects {
        dev: true,
        ..Effects::default()
    }
    .with_dev_label(&s.cfg.dev.label);
    let r: BulkResult = apply_bulk(&s, vec![id], eff).await?;
    if r.threads == 0 {
        return Err(AppError::not_found("thread not found"));
    }
    Ok(changed(&h, &r, |_| tpl::note("Moved to Dev")))
}
