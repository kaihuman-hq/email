//! `POST /api/v1/actions`: a batch of ops, applied in order. Every op runs on the web's own
//! core functions (one transaction per thread, Gmail mirror rows in `imap_queue`); an op that
//! fails does not stop the next. `undo` is the inverse op list.

use axum::Json;
use axum::extract::State;

use super::conv::{self, ApiError, ApiResult};
use super::model::{ActionsIn, ActionsOut, Op, OpResult};
use crate::db::rules::RuleAction;
use crate::db::trash::{self, Untrash};
use crate::db::{Container, now_unix, read_state, thread_state, threads, zero};
use crate::web::error::{AppError, AppResult};
use crate::web::move_routes::{Always, move_thread_core};
use crate::web::workflow_routes::{push_ops, queue_failed};
use crate::web::{
    AppState, UiEvent, routes, stack_routes::group_move_core, stack_routes::group_trash_core,
    state_routes,
};

const MAX_OPS: usize = 50;
const MAX_IDS: usize = 500;

pub async fn actions(
    State(s): State<AppState>,
    Json(input): Json<ActionsIn>,
) -> ApiResult<Json<ActionsOut>> {
    if input.ops.len() > MAX_OPS {
        return Err(ApiError::bad("too_many_ops", "at most 50 ops per request"));
    }
    let mut results = Vec::with_capacity(input.ops.len());
    for op in &input.ops {
        results.push(match run(&s, op).await {
            Ok(undo) => OpResult {
                ok: true,
                error: None,
                undo: (!undo.is_empty()).then_some(undo),
            },
            Err(e) => OpResult {
                ok: false,
                error: Some(e.1),
                undo: None,
            },
        });
    }
    let (counts, open, needs_you) =
        s.db.call(|c| {
            Ok((
                conv::counts(c)?,
                zero::open_count(c)?,
                threads::needs_action_count(c)?,
            ))
        })
        .await
        .map_err(AppError::from)?;
    Ok(Json(ActionsOut {
        results,
        counts,
        open,
        needs_you,
    }))
}

fn parse_ids(ids: &[String]) -> AppResult<Vec<i64>> {
    if ids.len() > MAX_IDS {
        return Err(AppError::bad("too many ids"));
    }
    ids.iter()
        .map(|i| {
            i.parse()
                .map_err(|_| AppError::bad(format!("bad id `{i}`")))
        })
        .collect()
}

fn strs(ids: &[i64]) -> Vec<String> {
    ids.iter().map(i64::to_string).collect()
}

/// `Move` ops that put threads back where they were, one op per previous container.
fn move_back(prev: &[(i64, Container)]) -> Vec<Op> {
    let mut out: Vec<Op> = Vec::new();
    for (id, c) in prev {
        match out.iter_mut().find_map(|o| match o {
            Op::Move { to, ids, .. } if to == c.as_str() => Some(ids),
            _ => None,
        }) {
            Some(ids) => ids.push(id.to_string()),
            None => out.push(Op::Move {
                ids: vec![id.to_string()],
                to: c.as_str().into(),
                always: Some(false),
            }),
        }
    }
    out
}

fn container(s: &str) -> AppResult<Container> {
    s.parse().map_err(AppError::bad)
}

async fn prior(s: &AppState, id: i64) -> AppResult<(Container, thread_state::ThreadState)> {
    s.db.call(move |c| {
        let t = threads::get_thread(c, id)?;
        let st = thread_state::get(c, id)?;
        Ok(t.zip(st))
    })
    .await?
    .and_then(|(t, st)| Some((t.container.parse().ok()?, st)))
    .ok_or_else(|| AppError::not_found("thread not found"))
}

/// Run one op over its ids; the first failure ends the op (earlier ids stay applied and
/// their inverse is still reported through the error-free part only when all succeed, so a
/// failed op carries no undo).
async fn run(s: &AppState, op: &Op) -> AppResult<Vec<Op>> {
    match op {
        Op::Done { ids } => {
            let mut prev = Vec::new();
            for id in parse_ids(ids)? {
                let (c, _) = prior(s, id).await?;
                routes::apply_container(s, id, Container::Done).await?;
                if c != Container::Done {
                    prev.push((id, c));
                }
            }
            Ok(move_back(&prev))
        }
        Op::Move { ids, to, always } => {
            let to = container(to)?;
            let mode = if *always == Some(false) {
                Always::No
            } else {
                Always::Implicit
            };
            let mut prev = Vec::new();
            for id in parse_ids(ids)? {
                let (m, _) = move_thread_core(s, id, to, mode).await?;
                if m.previous != to {
                    prev.push((id, m.previous));
                }
            }
            Ok(move_back(&prev))
        }
        Op::Trash { ids } => {
            let ids = parse_ids(ids)?;
            let mut done = Vec::new();
            for id in ids {
                if !s.db.call(move |c| trash::trash(c, id)).await? {
                    return Err(AppError::not_found("thread not found"));
                }
                crate::trash::schedule(s, id);
                let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: id });
                done.push(id);
            }
            Ok(vec![Op::Untrash { ids: strs(&done) }])
        }
        Op::Untrash { ids } => {
            let mut done = Vec::new();
            for id in parse_ids(ids)? {
                match s.db.call(move |c| trash::untrash(c, id)).await? {
                    Untrash::Restored => {
                        let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: id });
                        done.push(id);
                    }
                    Untrash::Committed => {
                        return Err(AppError(
                            axum::http::StatusCode::CONFLICT,
                            "already moved to Gmail's Trash".into(),
                        ));
                    }
                    Untrash::NotFound => return Err(AppError::not_found("thread not found")),
                }
            }
            Ok(vec![Op::Trash { ids: strs(&done) }])
        }
        Op::Read { ids } | Op::Unread { ids } => {
            let read = matches!(op, Op::Read { .. });
            let mut changed = Vec::new();
            for id in parse_ids(ids)? {
                if set_read(s, id, read).await? {
                    changed.push(id);
                }
            }
            if changed.is_empty() {
                return Ok(Vec::new());
            }
            let ids = strs(&changed);
            Ok(vec![if read {
                Op::Unread { ids }
            } else {
                Op::Read { ids }
            }])
        }
        Op::Snooze { ids, until } => {
            let mut undo = Vec::new();
            for id in parse_ids(ids)? {
                let (_, st) = prior(s, id).await?;
                if !state_routes::snooze_core(s, id, *until).await? {
                    return Err(AppError::not_found("thread not found"));
                }
                undo.push(snooze_undo(id, st.snoozed_until));
            }
            Ok(undo)
        }
        Op::Unsnooze { ids } => {
            let mut undo = Vec::new();
            for id in parse_ids(ids)? {
                let (_, st) = prior(s, id).await?;
                if !state_routes::unsnooze_core(s, id).await? {
                    return Err(AppError::not_found("thread not found"));
                }
                if st.snoozed_until.is_some_and(|t| t > now_unix()) {
                    undo.push(snooze_undo(id, st.snoozed_until));
                }
            }
            Ok(undo)
        }
        Op::Todo { ids, on, prev } | Op::Aside { ids, on, prev } => {
            let todo = matches!(op, Op::Todo { .. });
            let (on, prev) = (*on, prev.clone());
            let mut undo = Vec::new();
            for id in parse_ids(ids)? {
                let (_, st) = prior(s, id).await?;
                let before = if todo { st.todo } else { st.pinned };
                let p = prev.clone();
                let found =
                    s.db.call(move |c| {
                        let tx = c.transaction()?;
                        let ops = if todo {
                            thread_state::set_todo(&tx, id, on, p.as_deref())?
                        } else {
                            thread_state::set_pinned(&tx, id, on)?
                        };
                        let found = ops.is_some();
                        if let Some(o) = ops {
                            push_ops(&tx, crate::db::workflow::merge_ops(o))?;
                        }
                        tx.commit()?;
                        Ok(found)
                    })
                    .await
                    .map_err(queue_failed)?;
                if !found {
                    return Err(AppError::not_found("thread not found"));
                }
                let _ = s.imap_tx.try_send(crate::imap::ImapCommand::Wake);
                crate::web::workflow_routes::notify(s, &[id]);
                if before != on {
                    let ids = vec![id.to_string()];
                    undo.push(if todo {
                        Op::Todo {
                            ids,
                            on: before,
                            prev: None,
                        }
                    } else {
                        Op::Aside {
                            ids,
                            on: before,
                            prev: None,
                        }
                    });
                }
            }
            Ok(undo)
        }
        Op::Screen {
            addr,
            decision,
            target,
        } => {
            let action: RuleAction = decision.parse().map_err(AppError::bad)?;
            let target = match target.as_deref() {
                None | Some("") => Container::NeedsAnswer,
                Some(t) => container(t)?,
            };
            let a = addr.trim().to_ascii_lowercase();
            let ids: Vec<i64> =
                s.db.call(move |c| {
                    Ok(threads::list_screener(c, i64::MAX)?
                        .into_iter()
                        .filter(|r| r.from_addr.to_ascii_lowercase() == a)
                        .map(|r| r.thread.gm_thrid)
                        .collect())
                })
                .await?;
            if ids.is_empty() {
                return Err(AppError::not_found("no screener thread from this sender"));
            }
            let (moves, _) = routes::screener_decide_core(s, ids, action, target, false).await?;
            let back: Vec<_> = moves
                .iter()
                .map(|(id, _)| (*id, Container::Screener))
                .collect();
            Ok(move_back(&back))
        }
        Op::StackDone { key, from } => {
            let from = container(from)?;
            let m = group_move_core(s, key.clone(), Container::Done, Some(from)).await?;
            let back: Vec<_> = m.moved.iter().map(|p| (p.gm_thrid, p.previous)).collect();
            Ok(move_back(&back))
        }
        Op::StackTrash { key, from } => {
            let from = container(from)?;
            let t = group_trash_core(s, key.clone(), Some(from)).await?;
            Ok(if t.ids.is_empty() {
                Vec::new()
            } else {
                vec![Op::Untrash { ids: strs(&t.ids) }]
            })
        }
    }
}

fn snooze_undo(id: i64, before: Option<i64>) -> Op {
    let ids = vec![id.to_string()];
    match before.filter(|t| *t > now_unix()) {
        Some(until) => Op::Snooze { ids, until },
        None => Op::Unsnooze { ids },
    }
}

/// Mark a thread read / newest message unread, mirrored as a `\Seen` row. `true` = something
/// changed.
async fn set_read(s: &AppState, id: i64, read: bool) -> AppResult<bool> {
    let uids =
        s.db.call(move |c| {
            if threads::get_thread(c, id)?.is_none() {
                return Ok(None);
            }
            let tx = c.transaction()?;
            let uids = if read {
                threads::mark_thread_read(&tx, id)?
            } else {
                read_state::mark_thread_unread(&tx, id)?.unwrap_or_default()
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
                    vec![crate::db::workflow::GmailOp::Flags {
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
        let _ = s.imap_tx.try_send(crate::imap::ImapCommand::Wake);
        let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: id });
    }
    Ok(!uids.is_empty())
}
