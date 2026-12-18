//! `POST /threads/{id}/container`: move a thread; with `always=1` also save a sender rule
//! so future mail from its sender lands in the same container (docs/workflow-api.md).
//! `POST /rules`: save an allow rule (undo of an "always" that replaced one).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::error::{AppError, AppResult};
use super::routes::apply_container_via;
use super::{AppState, templates};
use crate::config::Config;
use crate::db::rules::Remembered;
use crate::db::{Container, DbResult, rules};

#[derive(Deserialize)]
pub struct MoveForm {
    container: String,
    /// `1` / `true`: also remember the sender ("always for a@b.c").
    #[serde(default)]
    always: String,
}

/// The rule a move saved. `kind` `sender`: `pattern` (undo: `/rules`); `stack`: `id`, `key`,
/// `name` (undo: `DELETE /smart-rules/{id}` when `created`, else `POST /groups/rule`).
#[derive(Serialize)]
pub(crate) struct RuleOut {
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pattern: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    /// Newly created by this request (undo deletes it only then).
    created: bool,
    /// Target of the rule this request replaced (undo restores it).
    previous: Option<Container>,
}

#[derive(Serialize)]
pub(crate) struct Moved {
    pub(crate) gm_thrid: i64,
    pub(crate) container: Container,
    pub(crate) previous: Container,
    pub(crate) rule: Option<RuleOut>,
    /// Sender whose block rule kept the implicit rule from being saved.
    #[serde(skip_serializing_if = "Option::is_none")]
    blocked: Option<String>,
}

/// Containers a sender rule may route to: the sorting ones. Done would hide new mail,
/// Waiting is per conversation and Screener is the absence of a rule.
pub fn always_allowed(c: Container) -> bool {
    matches!(
        c,
        Container::NeedsAnswer | Container::Feed | Container::PaperTrail
    )
}

/// Newest sender of the thread who is not me. `Ok(None)` = unknown thread; `Some(None)` =
/// only my own messages.
fn other_sender(c: &Connection, cfg: &Config, gm_thrid: i64) -> DbResult<Option<Option<String>>> {
    if crate::db::threads::get_thread(c, gm_thrid)?.is_none() {
        return Ok(None);
    }
    let mut stmt = c.prepare_cached(
        "SELECT from_addr FROM messages WHERE gm_thrid = ?1 ORDER BY received_at DESC, id DESC",
    )?;
    let addrs = stmt
        .query_map([gm_thrid], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some(
        addrs
            .into_iter()
            .map(|a| a.trim().to_ascii_lowercase())
            .find(|a| a.contains('@') && !cfg.is_own_address(a)),
    ))
}

/// Stack key and title of a thread, when it belongs to a stack.
fn thread_stack(c: &Connection, gm_thrid: i64) -> DbResult<Option<(String, String)>> {
    use rusqlite::OptionalExtension;
    let key: Option<String> = c
        .query_row(
            "SELECT group_key FROM threads WHERE gm_thrid = ?1",
            [gm_thrid],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    match key.filter(|k| !k.is_empty()) {
        Some(k) => {
            let title = super::stack_routes::title_of(c, &k)?;
            Ok(Some((k, title)))
        }
        None => Ok(None),
    }
}

/// Save the sender rule; `Err(pattern)` when a block rule keeps it.
async fn remember(
    s: &AppState,
    sender: String,
    target: Container,
) -> AppResult<Result<RuleOut, String>> {
    Ok(
        match s
            .db
            .call(move |c| rules::remember_sender(c, &sender, target))
            .await?
        {
            Remembered::Saved { rule, previous } => Ok(RuleOut {
                kind: "sender",
                pattern: Some(rule.pattern),
                id: None,
                key: None,
                name: None,
                title: None,
                created: previous.is_none(),
                previous,
            }),
            Remembered::Blocked(r) => Err(r.pattern),
        },
    )
}

pub async fn move_thread(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<MoveForm>,
) -> AppResult<Response> {
    if f.container.trim() == "todo" {
        return mark_todo(&s, &h, id).await;
    }
    let target: Container = f.container.parse().map_err(AppError::bad)?;
    let flag = f.always.trim().to_ascii_lowercase();
    let always = match flag.as_str() {
        "1" | "true" | "on" | "yes" => Always::Yes,
        "0" | "false" | "off" | "no" => Always::No,
        _ => Always::Implicit,
    };
    let (moved, note) = move_thread_core(&s, id, target, always, "key").await?;
    let wants_json = h
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("application/json"));
    let mut res = if wants_json {
        axum::Json(moved).into_response()
    } else {
        templates::note(&note).into_response()
    };
    // Zero plan F2: a move that crossed a learning bar also carries the rule suggestion.
    let t = super::suggest_routes::trigger(&s, id).await;
    res.headers_mut().insert("hx-trigger", t);
    Ok(res)
}

/// Whether a move also saves a rule.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Always {
    /// Explicit "always": 400 for a non-sorting target, 409 for a blocked sender.
    Yes,
    /// Sorting targets save a stack / sender rule; never fails the move.
    Implicit,
    /// Plain move.
    No,
}

/// Move one thread (and maybe save a rule). Returns the JSON shape and the web's toast text.
pub(crate) async fn move_thread_core(
    s: &AppState,
    id: i64,
    target: Container,
    always: Always,
    via: &'static str,
) -> AppResult<(Moved, String)> {
    let implicit = always == Always::Implicit;
    let always = always == Always::Yes;
    let s = s.clone();
    let mut rule = None;
    let mut blocked_by = None;
    if always {
        if !always_allowed(target) {
            return Err(AppError::bad(format!(
                "“always” works for Needs answer, Feed and Records, not {}",
                templates::label(target)
            )));
        }
        let cfg = std::sync::Arc::clone(&s.cfg);
        let sender =
            s.db.call(move |c| other_sender(c, &cfg, id))
                .await?
                .ok_or_else(|| AppError::not_found("thread not found"))?
                .ok_or_else(|| AppError::bad("No other sender in this conversation to remember"))?;
        match remember(&s, sender, target).await? {
            Ok(r) => rule = Some(r),
            Err(p) => return Err(blocked(&p)),
        }
    } else if implicit && always_allowed(target) {
        // Moving is a decision: new mail of the stack (else the sender) follows it. Never
        // fails the move.
        let cfg = std::sync::Arc::clone(&s.cfg);
        let plan =
            s.db.call(move |c| {
                let stack = thread_stack(c, id)?;
                let sender = other_sender(c, &cfg, id)?.flatten();
                Ok((stack, sender))
            })
            .await?;
        match plan {
            (Some((key, title)), _) => {
                let r = super::stack_routes::save_rule(&s, &key, target).await?;
                rule = Some(RuleOut {
                    kind: "stack",
                    pattern: None,
                    id: Some(r.id),
                    key: Some(key),
                    name: Some(r.name),
                    title: Some(title),
                    created: r.created,
                    previous: r.previous,
                });
            }
            (None, Some(sender)) => match remember(&s, sender, target).await? {
                Ok(r) => rule = Some(r),
                Err(p) => blocked_by = Some(p),
            },
            (None, None) => {}
        }
    }
    let previous = apply_container_via(&s, id, target, via).await?;
    let mut note = format!("Moved to {}", templates::label(target));
    match &rule {
        Some(r) if r.kind == "stack" => note.push_str(&format!(
            " · new mail in {} goes there",
            r.title.as_deref().unwrap_or_default()
        )),
        Some(r) if always => note.push_str(&format!(
            " · always for {}",
            r.pattern.as_deref().unwrap_or_default()
        )),
        Some(r) => note.push_str(&format!(
            " · new mail from {} goes there",
            r.pattern.as_deref().unwrap_or_default()
        )),
        None => {}
    }
    let moved = Moved {
        gm_thrid: id,
        container: target,
        previous,
        rule,
        blocked: blocked_by,
    };
    Ok((moved, note))
}

/// Pseudo container `todo`: keep the thread as a to-do (moves it to Done with the `To do`
/// label). The answer has the shape of a normal move (`container` is `done`).
async fn mark_todo(s: &AppState, h: &HeaderMap, id: i64) -> AppResult<Response> {
    let (previous, ops) =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let prev = crate::db::threads::get_thread(&tx, id)?
                .and_then(|t| t.container.parse::<Container>().ok());
            let ops = crate::db::thread_state::set_todo(&tx, id, true, None)?
                .map(crate::db::workflow::merge_ops);
            if let Some(o) = &ops {
                super::workflow_routes::push_ops(&tx, o.clone())?;
            }
            tx.commit()?;
            Ok((prev, ops))
        })
        .await
        .map_err(super::workflow_routes::queue_failed)?;
    let (Some(previous), Some(_)) = (previous, ops) else {
        return Err(AppError::not_found("thread not found"));
    };
    let _ = s.imap_tx.try_send(crate::imap::ImapCommand::Wake);
    super::workflow_routes::notify(s, &[id]);
    let wants_json = h
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("application/json"));
    let mut res = if wants_json {
        axum::Json(Moved {
            gm_thrid: id,
            container: Container::Done,
            previous,
            rule: None,
            blocked: None,
        })
        .into_response()
    } else {
        templates::note("Added to To do").into_response()
    };
    res.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    Ok(res)
}

/// 409 for an "always" on a blocked sender: the block stays; the client moves plainly.
fn blocked(pattern: &str) -> AppError {
    AppError(
        StatusCode::CONFLICT,
        format!("{pattern} is blocked; not remembering it for a container"),
    )
}

#[derive(Deserialize)]
pub struct RuleForm {
    pattern: String,
    container: String,
}

/// `POST /rules`: allow rule `pattern → container` (sorting containers only). Never
/// overwrites a block rule (409).
pub async fn save_rule(State(s): State<AppState>, Form(f): Form<RuleForm>) -> AppResult<Response> {
    let target: Container = f.container.parse().map_err(AppError::bad)?;
    if !always_allowed(target) || f.pattern.trim().is_empty() {
        return Err(AppError::bad(
            "A sender rule needs a pattern and Needs answer, Feed or Records",
        ));
    }
    match s
        .db
        .call(move |c| rules::remember_sender(c, &f.pattern, target))
        .await?
    {
        Remembered::Saved { rule, .. } => {
            let mut res = templates::note(&format!(
                "Rule saved: {} → {}",
                rule.pattern,
                templates::label(target)
            ))
            .into_response();
            res.headers_mut()
                .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
            Ok(res)
        }
        Remembered::Blocked(r) => Err(blocked(&r.pattern)),
    }
}
