//! Whole-stack move and delete (docs/workflow-api.md, "Stack move / delete"):
//! `POST /groups/move` (+ a stack rule for sorting containers), `POST /groups/trash`,
//! `POST /groups/rule` (undo of a rule change). Every thread of the stack is affected,
//! not only the rendered rows.

use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::post;
use axum::{Form, Router};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::error::{AppError, AppResult};
use super::move_routes::always_allowed;
use super::workflow_routes::{apply_bulk, changed};
use super::{AppState, UiEvent, templates};
use crate::db::smart_rules::{self, RuleError};
use crate::db::workflow as wf;
use crate::db::{Container, DbResult, threads};
use crate::workflow::smart::Effects;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/groups/move", post(group_move))
        .route("/groups/trash", post(group_trash))
        .route("/groups/rule", post(group_rule))
}

#[derive(Deserialize)]
pub struct MoveForm {
    key: String,
    /// Target container.
    to: String,
    /// Only threads currently in this container (the list the stack is shown in).
    from: Option<String>,
}

#[derive(Deserialize)]
pub struct TrashForm {
    key: String,
    from: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct RuleOut {
    pub(super) id: i64,
    pub(super) name: String,
    /// Newly created by this request (undo deletes it, `DELETE /smart-rules/{id}`).
    pub(super) created: bool,
    /// Target before this request changed it (undo: `POST /groups/rule`).
    pub(super) previous: Option<Container>,
}

#[derive(Serialize)]
pub(crate) struct Prev {
    pub gm_thrid: i64,
    pub previous: Container,
}

#[derive(Serialize)]
pub(crate) struct StackMoved {
    pub key: String,
    pub title: String,
    pub to: Container,
    pub threads: usize,
    pub moved: Vec<Prev>,
    pub rule: Option<RuleOut>,
}

#[derive(Serialize)]
pub(crate) struct StackTrashed {
    pub key: String,
    pub title: String,
    pub threads: usize,
    pub ids: Vec<i64>,
}

fn scope(f: &Option<String>) -> AppResult<Option<Container>> {
    match f.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(c) => c.parse().map(Some).map_err(AppError::bad),
    }
}

pub(super) fn title_of(c: &Connection, key: &str) -> DbResult<String> {
    let t: Option<String> = c
        .query_row(
            "SELECT group_title FROM threads WHERE group_key = ?1 AND group_title IS NOT NULL LIMIT 1",
            [key],
            |r| r.get(0),
        )
        .optional()?;
    Ok(t.filter(|t| !t.is_empty())
        .unwrap_or_else(|| key.to_string()))
}

fn rule_name(title: &str, to: Container) -> String {
    format!("Stack: {title} → {}", templates::label(to))
}

fn rule_err(e: RuleError) -> AppError {
    match e {
        RuleError::Invalid(m) => AppError::bad(m),
        RuleError::Db(e) => e.into(),
    }
}

/// `POST /groups/move`: every thread of the stack to `to`, mirrored to Gmail. For a
/// sorting container (needs-answer, feed, paper-trail) the stack also gets a rule
/// (`group_key = key -> move`) so future mail goes there.
pub async fn group_move(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<MoveForm>,
) -> AppResult<Response> {
    let to: Container = f.to.parse().map_err(AppError::bad)?;
    let from = scope(&f.from)?;
    let out = group_move_core(&s, f.key, to, from).await?;
    let ids = out.moved.iter().map(|p| p.gm_thrid).collect();
    let mut r = changed(&h, &out, |o| {
        templates::note(&format!(
            "Stack {} ({}) moved to {}",
            o.title,
            o.threads,
            templates::label(o.to)
        ))
    });
    // Zero plan F2: a move that crossed a learning bar also carries the rule suggestion.
    let t = super::suggest_routes::trigger_many(&s, ids).await;
    r.headers_mut().insert("hx-trigger", t);
    Ok(r)
}

/// Every thread of the stack (optionally only those in `from`) to `to`; sorting containers
/// also save the stack rule.
pub(crate) async fn group_move_core(
    s: &AppState,
    key: String,
    to: Container,
    from: Option<Container>,
) -> AppResult<StackMoved> {
    group_move_with(s, key, to, from, true).await
}

/// [`group_move_core`]; `rule = false` moves without saving the stack rule.
pub(crate) async fn group_move_with(
    s: &AppState,
    key: String,
    to: Container,
    from: Option<Container>,
    rule: bool,
) -> AppResult<StackMoved> {
    let key0 = key.clone();
    let (title, before) =
        s.db.call(move |c| {
            let mut before = Vec::new();
            for id in wf::group_thread_ids(c, &key, from)? {
                if let Some(t) = threads::get_thread(c, id)?
                    && let Ok(previous) = t.container.parse::<Container>()
                {
                    before.push(Prev {
                        gm_thrid: id,
                        previous,
                    });
                }
            }
            Ok((title_of(c, &key)?, before))
        })
        .await?;
    if before.is_empty() {
        return Err(AppError::not_found("stack not found"));
    }
    let ids = before.iter().map(|p| p.gm_thrid).collect();
    apply_bulk(
        s,
        ids,
        Effects {
            container: Some(to),
            ..Default::default()
        },
    )
    .await?;
    let rule = if rule && always_allowed(to) {
        Some(save_rule(s, &key0, to).await?)
    } else {
        None
    };
    Ok(StackMoved {
        key: key0,
        threads: before.len(),
        moved: before,
        to,
        rule,
        title,
    })
}

pub(super) async fn save_rule(s: &AppState, key: &str, to: Container) -> AppResult<RuleOut> {
    let key = key.to_string();
    let r =
        s.db.call(move |c| {
            let name = rule_name(&title_of(c, &key)?, to);
            Ok(smart_rules::upsert_stack_rule(c, &key, &name, to))
        })
        .await?
        .map_err(rule_err)?;
    Ok(RuleOut {
        id: r.rule.id,
        name: r.rule.name,
        created: r.created,
        previous: r.previous,
    })
}

#[derive(Deserialize)]
pub struct RuleForm {
    key: String,
    to: String,
}

/// `POST /groups/rule`: point the stack rule at a sorting container (undo of a changed
/// rule). Creates it when missing.
pub async fn group_rule(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<RuleForm>,
) -> AppResult<Response> {
    let to: Container = f.to.parse().map_err(AppError::bad)?;
    if !always_allowed(to) {
        return Err(AppError::bad(
            "A stack rule needs Needs answer, Feed or Records",
        ));
    }
    let r = save_rule(&s, &f.key, to).await?;
    Ok(changed(&h, &r, |r| {
        templates::note(&format!("Rule saved: {}", r.name))
    }))
}

/// `POST /groups/trash`: delete every thread of the stack like `/threads/{id}/trash`
/// (hidden now, Gmail Trash after the undo window). Makes no rule and keeps existing ones.
pub async fn group_trash(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<TrashForm>,
) -> AppResult<Response> {
    let from = scope(&f.from)?;
    let out = group_trash_core(&s, f.key, from).await?;
    let ids = out.ids.clone();
    let mut r = changed(&h, &out, |o| {
        templates::note(&format!("Stack {} ({}) deleted", o.title, o.threads))
    });
    let t = super::suggest_routes::trigger_many(&s, ids).await;
    r.headers_mut().insert("hx-trigger", t);
    Ok(r)
}

/// Delete every thread of the stack (optionally only those in `from`).
pub(crate) async fn group_trash_core(
    s: &AppState,
    key: String,
    from: Option<Container>,
) -> AppResult<StackTrashed> {
    let key0 = key.clone();
    let me = super::routes::my_addrs(s);
    let (title, ids, known) =
        s.db.call(move |c| {
            let ids = wf::group_thread_ids(c, &key, from)?;
            let mut done = Vec::new();
            for id in ids {
                if crate::db::triage_log::trash(c, id, "bulk", &me)? {
                    done.push(id);
                }
            }
            let known = !done.is_empty()
                || c.query_row(
                    "SELECT EXISTS(SELECT 1 FROM threads WHERE group_key = ?1)",
                    [&key],
                    |r| r.get::<_, bool>(0),
                )?;
            Ok((title_of(c, &key)?, done, known))
        })
        .await?;
    // A repeat (double send, stale row, stack already deleted or moved elsewhere) is not an
    // error: the stack exists, nothing is left to delete. Only an unknown key is a 404.
    if !known {
        return Err(AppError::not_found("stack not found"));
    }
    for &id in &ids {
        crate::trash::schedule(s, id);
        let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: id });
    }
    Ok(StackTrashed {
        key: key0,
        threads: ids.len(),
        ids,
        title,
    })
}
