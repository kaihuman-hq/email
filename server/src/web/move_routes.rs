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
use super::routes::apply_container;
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

#[derive(Serialize)]
struct RuleOut {
    pattern: String,
    /// Newly created by this request (undo deletes it only then).
    created: bool,
    /// Target of the allow rule this request replaced (undo restores it via `POST /rules`).
    previous: Option<Container>,
}

#[derive(Serialize)]
struct Moved {
    gm_thrid: i64,
    container: Container,
    previous: Container,
    rule: Option<RuleOut>,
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
    let always = matches!(f.always.trim(), "1" | "true" | "on" | "yes");
    let mut rule = None;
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
        rule = Some(
            match s
                .db
                .call(move |c| rules::remember_sender(c, &sender, target))
                .await?
            {
                Remembered::Saved { rule, previous } => RuleOut {
                    pattern: rule.pattern,
                    created: previous.is_none(),
                    previous,
                },
                Remembered::Blocked(r) => return Err(blocked(&r.pattern)),
            },
        );
    }
    let previous = apply_container(&s, id, target).await?;
    let mut note = format!("Moved to {}", templates::label(target));
    if let Some(r) = &rule {
        note.push_str(&format!(" · always for {}", r.pattern));
    }
    let wants_json = h
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("application/json"));
    let mut res = if wants_json {
        axum::Json(Moved {
            gm_thrid: id,
            container: target,
            previous,
            rule,
        })
        .into_response()
    } else {
        templates::note(&note).into_response()
    };
    res.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    Ok(res)
}

/// Pseudo container `todo`: keep the thread as a to-do (moves it to Done with the `To do`
/// label). The answer has the shape of a normal move (`container` is `done`).
async fn mark_todo(s: &AppState, h: &HeaderMap, id: i64) -> AppResult<Response> {
    let (previous, ops) =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let prev = crate::db::threads::get_thread(&tx, id)?
                .and_then(|t| t.container.parse::<Container>().ok());
            let ops = crate::db::thread_state::set_todo(&tx, id, true)?;
            tx.commit()?;
            Ok((prev, ops))
        })
        .await?;
    let (Some(previous), Some(ops)) = (previous, ops) else {
        return Err(AppError::not_found("thread not found"));
    };
    super::workflow_routes::queue_ops(s, crate::db::workflow::merge_ops(ops)).await;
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
