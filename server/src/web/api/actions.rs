//! `POST /api/v1/actions`: a batch of ops, applied in order. Every op runs on the web's own
//! core functions (one transaction per thread, Gmail mirror rows in `imap_queue`); an op that
//! fails does not stop the next. `undo` is the inverse op list. The v2 ops (mute, needs,
//! remind, label, project, delete_after, spam, not_spam, stack_move) live in `ops2`.

use axum::Json;
use axum::extract::State;

use super::conv::{self, ApiError, ApiResult};
use super::model::{ActionsIn, ActionsOut, Op, OpResult};
use crate::db::rules::RuleAction;
use crate::db::trash::Untrash;
use crate::db::{Container, now_unix, read_state, thread_state, threads, zero};
use crate::web::error::{AppError, AppResult};
use crate::web::move_routes::{Always, move_thread_core};
use crate::web::workflow_routes::{push_ops, queue_failed};
use crate::web::{
    AppState, UiEvent, routes, stack_routes::group_move_core, stack_routes::group_trash_core,
    state_routes,
};

mod ops2;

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
        let mut undo = Vec::new();
        let (mut done, mut rule_id, mut unsub_failed) = (None, None, false);
        let r = match op {
            Op::Sweep(a) => match sweep_op(&s, a, &mut undo).await {
                Ok(d) => {
                    done = Some(d.done);
                    rule_id = d.rule_id;
                    unsub_failed = d.unsub_failed;
                    Ok(())
                }
                Err(e) => Err(e),
            },
            _ => run(&s, op, &mut undo).await,
        };
        let undo = (!undo.is_empty()).then_some(undo);
        let suggest = match r {
            Ok(()) => suggest_for(&s, op).await,
            Err(_) => None,
        };
        results.push(match r {
            Ok(()) => OpResult {
                ok: true,
                error: None,
                undo,
                suggest,
                done: done.clone(),
                rule_id,
                unsub_failed,
            },
            Err(e) => OpResult {
                ok: false,
                error: Some(e.1),
                undo,
                suggest,
                done: done.clone(),
                rule_id,
                unsub_failed,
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

/// Op `sweep`: act through `zero::sweep::act`; the undo is one `sweep_undo` op.
async fn sweep_op(
    s: &AppState,
    a: &crate::zero::sweep::SweepAct,
    undo: &mut Vec<Op>,
) -> AppResult<crate::zero::sweep::SweepDone> {
    let me = routes::my_addrs(s);
    let (d, u) = crate::zero::sweep::act(s, a, &me).await?;
    if !u.is_null() {
        undo.push(Op::SweepUndo { undo: u });
    }
    Ok(d)
}

/// The rule suggestion a done / trash / move op earned (first of its threads; none on error).
async fn suggest_for(s: &AppState, op: &Op) -> Option<crate::zero::suggest::Suggestion> {
    let (Op::Done { ids } | Op::Trash { ids } | Op::Move { ids, .. }) = op else {
        return None;
    };
    let ids: Vec<i64> = ids.iter().filter_map(|i| i.parse().ok()).collect();
    let me = routes::my_addrs(s);
    s.db.call(move |c| {
        let now = now_unix();
        for id in ids {
            if let Some(g) = crate::zero::suggest::after_action(c, id, now, &me)? {
                return Ok(Some(g));
            }
        }
        Ok(None)
    })
    .await
    .unwrap_or_else(|e| {
        tracing::warn!(error = %e, "rule suggestion failed");
        None
    })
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

/// Add `Move` ops that put threads back where they were, one op per previous container.
fn move_back(out: &mut Vec<Op>, prev: &[(i64, Container)]) {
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

/// Run one op over its ids; the first failure ends the op. Earlier ids stay applied, and
/// `undo` holds the inverse of exactly those (also when this returns an error).
async fn run(s: &AppState, op: &Op, undo: &mut Vec<Op>) -> AppResult<()> {
    run_via(s, op, undo, "api").await
}

/// [`run`] with the `triage_log` `via` of done / move / trash (`sweep` for Sweep acts).
pub(crate) async fn run_via(
    s: &AppState,
    op: &Op,
    undo: &mut Vec<Op>,
    via: &'static str,
) -> AppResult<()> {
    match op {
        Op::Done { ids } => {
            for id in parse_ids(ids)? {
                let (c, st) = prior(s, id).await?;
                routes::apply_container_via(s, id, Container::Done, via).await?;
                if st.todo {
                    // Done completes a to-do (the thread stays in Done); undo makes it one again.
                    undo.push(Op::Todo {
                        ids: vec![id.to_string()],
                        on: true,
                        prev: st.todo_prev,
                    });
                } else if c != Container::Done {
                    move_back(undo, &[(id, c)]);
                }
            }
            Ok(())
        }
        Op::Move { ids, to, always } => {
            let to = container(to)?;
            let mode = if *always == Some(false) {
                Always::No
            } else {
                Always::Implicit
            };
            for id in parse_ids(ids)? {
                let (m, _) = move_thread_core(s, id, to, mode, via).await?;
                if m.previous != to {
                    move_back(undo, &[(id, m.previous)]);
                }
            }
            Ok(())
        }
        Op::Trash { ids } => {
            for id in parse_ids(ids)? {
                let me = routes::my_addrs(s);
                if !s
                    .db
                    .call(move |c| crate::db::triage_log::trash(c, id, via, &me))
                    .await?
                {
                    return Err(AppError::not_found("thread not found"));
                }
                crate::trash::schedule(s, id);
                let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: id });
                add_id(undo, id, |ids| Op::Untrash { ids });
            }
            Ok(())
        }
        Op::Untrash { ids } => {
            for id in parse_ids(ids)? {
                match crate::web::workflow_routes::untrash_clearing(s, id).await? {
                    Untrash::Restored => {
                        let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: id });
                        add_id(undo, id, |ids| Op::Trash { ids });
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
            Ok(())
        }
        Op::Read { ids } | Op::Unread { ids } => {
            let read = matches!(op, Op::Read { .. });
            for id in parse_ids(ids)? {
                if set_read(s, id, read).await? {
                    if read {
                        add_id(undo, id, |ids| Op::Unread { ids });
                    } else {
                        add_id(undo, id, |ids| Op::Read { ids });
                    }
                }
            }
            Ok(())
        }
        Op::Snooze { ids, until } => {
            for id in parse_ids(ids)? {
                let (_, st) = prior(s, id).await?;
                if !state_routes::snooze_core(s, id, *until).await? {
                    return Err(AppError::not_found("thread not found"));
                }
                undo.push(snooze_undo(id, st.snoozed_until));
            }
            Ok(())
        }
        Op::Unsnooze { ids } => {
            for id in parse_ids(ids)? {
                let (_, st) = prior(s, id).await?;
                if !state_routes::unsnooze_core(s, id).await? {
                    return Err(AppError::not_found("thread not found"));
                }
                if st.snoozed_until.is_some_and(|t| t > now_unix()) {
                    undo.push(snooze_undo(id, st.snoozed_until));
                }
            }
            Ok(())
        }
        Op::Todo { ids, on, prev } | Op::Aside { ids, on, prev } => {
            let todo = matches!(op, Op::Todo { .. });
            let (on, prev) = (*on, prev.clone());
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
            Ok(())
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
            move_back(undo, &back);
            Ok(())
        }
        Op::StackDone { key, from } => {
            let from = container(from)?;
            let m = group_move_core(s, key.clone(), Container::Done, Some(from)).await?;
            let back: Vec<_> = m.moved.iter().map(|p| (p.gm_thrid, p.previous)).collect();
            move_back(undo, &back);
            Ok(())
        }
        Op::StackTrash { key, from } => {
            let from = container(from)?;
            let t = group_trash_core(s, key.clone(), Some(from)).await?;
            if !t.ids.is_empty() {
                undo.push(Op::Untrash { ids: strs(&t.ids) });
            }
            Ok(())
        }
        Op::SweepUndo { undo: u } => crate::zero::sweep::undo(s, u).await,
        Op::Sweep(_) => Err(AppError::bad("op sweep inside an undo list")),
        _ => ops2::run(s, op, undo).await,
    }
}

/// Add `id` to the undo op of the kind `mk` builds (one op per kind).
fn add_id(undo: &mut Vec<Op>, id: i64, mk: fn(Vec<String>) -> Op) {
    let kind = std::mem::discriminant(&mk(Vec::new()));
    for o in undo.iter_mut() {
        if std::mem::discriminant(&*o) == kind {
            match o {
                Op::Untrash { ids } | Op::Trash { ids } | Op::Read { ids } | Op::Unread { ids } => {
                    ids.push(id.to_string());
                    return;
                }
                _ => {}
            }
        }
    }
    undo.push(mk(vec![id.to_string()]));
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
