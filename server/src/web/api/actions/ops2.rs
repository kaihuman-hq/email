//! Mobile v2 ops (plan `docs/plans/mobile2-plan.md`, section 3, "Ops (S3)"): mute, needs,
//! remind, label, project, delete_after, spam, not_spam, stack_move. Each runs on the web's
//! own cores (Gmail mirror rows in `imap_queue`); `undo` restores the state read before the
//! op, one op per distinct inverse.

use axum::http::StatusCode;

use super::super::model::{Id, Op};
use super::{container, move_back, parse_ids, prior};
use crate::db::projects::{self, ProjectError};
use crate::db::trash::{self, Untrash};
use crate::db::{Container, now_unix, thread_state, threads, workflow as wf};
use crate::imap::{MoveDest, SpamAction};
use crate::web::delete_after_routes::{self as dar, Mode};
use crate::web::error::{AppError, AppResult};
use crate::web::stack_routes::group_move_with;
use crate::web::workflow_routes::{apply_bulk, notify, queue_failed, spam_core, untrash_clearing};
use crate::web::{AppState, UiEvent, state_routes};
use crate::workflow::delete_after as da;
use crate::workflow::smart::Effects;

const MAX_DAYS: i64 = 3650;

fn code(c: &str) -> AppError {
    AppError::bad(c)
}

fn conflict(c: &str) -> AppError {
    AppError(StatusCode::CONFLICT, c.into())
}

/// The ids list of a v2 op (`None` for ops without one).
fn ids_of(op: &mut Op) -> Option<&mut Vec<Id>> {
    match op {
        Op::Mute { ids, .. }
        | Op::Needs { ids, .. }
        | Op::Remind { ids, .. }
        | Op::Label { ids, .. }
        | Op::Project { ids, .. }
        | Op::DeleteAfter { ids, .. }
        | Op::Spam { ids }
        | Op::NotSpam { ids } => Some(ids),
        _ => None,
    }
}

/// Add `op` to `out`, merging its ids into an op equal in everything but the ids.
fn group(out: &mut Vec<Op>, mut op: Op) {
    let Some(new) = ids_of(&mut op).map(std::mem::take) else {
        out.push(op);
        return;
    };
    for o in out.iter_mut() {
        let mut k = o.clone();
        if let Some(i) = ids_of(&mut k) {
            i.clear();
        }
        if k == op
            && let Some(i) = ids_of(o)
        {
            i.extend(new);
            return;
        }
    }
    if let Some(i) = ids_of(&mut op) {
        *i = new;
    }
    out.push(op);
}

fn one(id: i64) -> Vec<Id> {
    vec![id.to_string()]
}

/// Container, muted, needs-action and unread count of a thread.
struct Snap {
    container: Container,
    muted: bool,
    needs: bool,
    unread: i64,
}

async fn snap(s: &AppState, id: i64) -> AppResult<Snap> {
    s.db.call(move |c| {
        use rusqlite::OptionalExtension;
        Ok(c.query_row(
            "SELECT container, muted, needs_action, unread_count FROM threads
             WHERE gm_thrid = ?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, bool>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()?)
    })
    .await?
    .and_then(|(c, muted, needs, unread)| {
        Some(Snap {
            container: c.parse().ok()?,
            muted,
            needs,
            unread,
        })
    })
    .ok_or_else(|| AppError::not_found("thread not found"))
}

async fn labels_of(s: &AppState, id: i64) -> AppResult<Vec<String>> {
    Ok(s.db.call(move |c| wf::thread_labels(c, id)).await?)
}

/// A label the `label` op may add or remove: a user label that the app does not manage
/// (To do, Snoozed, Muted, Dev, `c/*`, delete schedule), no project, no size label.
fn label_ok(l: &str, dev_label: &str) -> bool {
    let low = l.to_lowercase();
    !l.is_empty()
        && !l.contains(['\r', '\n'])
        && crate::imap::labels::is_user_label(l)
        && !thread_state::is_app_label(l, dev_label)
        && !(low == "projects" || low.starts_with("projects/"))
        && !low.starts_with("delete/")
        && !low.starts_with("size/")
}

/// Run one v2 op. Like `actions::run`: the first failure ends the op and `undo` holds the
/// inverse of the ids already applied.
pub(super) async fn run(s: &AppState, op: &Op, undo: &mut Vec<Op>) -> AppResult<()> {
    match op {
        Op::Mute { ids, on } => mute(s, ids, *on, undo).await,
        Op::Needs { ids, on } => {
            for id in parse_ids(ids)? {
                let before = snap(s, id).await?.needs;
                let on = *on;
                if !s.db.call(move |c| wf::set_needs_action(c, id, on)).await? {
                    return Err(AppError::not_found("thread not found"));
                }
                notify(s, &[id]);
                if before != on {
                    group(
                        undo,
                        Op::Needs {
                            ids: one(id),
                            on: before,
                        },
                    );
                }
            }
            Ok(())
        }
        Op::Remind { ids, at } => {
            let now = now_unix();
            if *at < 0 || (*at != 0 && *at <= now) {
                return Err(code("bad_time"));
            }
            let new = (*at != 0).then_some(*at);
            for id in parse_ids(ids)? {
                let (_, st) = prior(s, id).await?;
                if !state_routes::remind_core(s, id, *at).await? {
                    return Err(AppError::not_found("thread not found"));
                }
                let old = st.remind_at.filter(|t| *t > now);
                if old != new {
                    group(
                        undo,
                        Op::Remind {
                            ids: one(id),
                            at: old.unwrap_or(0),
                        },
                    );
                }
            }
            Ok(())
        }
        Op::Label { ids, add, remove } => label(s, ids, add, remove, undo).await,
        Op::Project { ids, add, remove } => project(s, ids, add, remove, undo).await,
        Op::DeleteAfter { ids, days, restore } => {
            delete_after(s, ids, *days, restore.as_deref(), undo).await
        }
        Op::Spam { ids } => {
            for id in parse_ids(ids)? {
                let was: Option<bool> =
                    s.db.call(move |c| {
                        use rusqlite::OptionalExtension;
                        Ok(c.query_row(
                            "SELECT trashed_at IS NOT NULL FROM threads WHERE gm_thrid = ?1",
                            [id],
                            |r| r.get(0),
                        )
                        .optional()?)
                    })
                    .await?;
                let Some(was) = was else {
                    return Err(AppError::not_found("thread not found"));
                };
                if was {
                    // Already reported: nothing to change, nothing to undo. A thread in Trash
                    // (deleted, not reported) is refused, so the app shows no false success.
                    let junk: bool =
                        s.db.call(move |c| {
                            Ok(c.query_row(
                                "SELECT trash_dest = 'junk' FROM threads WHERE gm_thrid = ?1",
                                [id],
                                |r| r.get::<_, Option<bool>>(0),
                            )?
                            .unwrap_or(false))
                        })
                        .await?;
                    if junk {
                        continue;
                    }
                    return Err(conflict("deleted"));
                }
                if !s
                    .db
                    .call(move |c| trash::trash_to(c, id, MoveDest::Junk))
                    .await?
                {
                    return Err(AppError::not_found("thread not found"));
                }
                crate::trash::schedule(s, id);
                let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: id });
                group(undo, Op::NotSpam { ids: one(id) });
            }
            Ok(())
        }
        Op::NotSpam { ids } => {
            for id in parse_ids(ids)? {
                not_spam(s, id, undo).await?;
            }
            Ok(())
        }
        Op::StackMove {
            key,
            from,
            to,
            always,
        } => {
            let (from, to) = (container(from)?, container(to)?);
            if from == to {
                return Err(code("same_container"));
            }
            let rule = *always != Some(false);
            let m = group_move_with(s, key.clone(), to, Some(from), rule).await?;
            let back: Vec<_> = m
                .moved
                .iter()
                .filter(|p| p.previous != to)
                .map(|p| (p.gm_thrid, p.previous))
                .collect();
            move_back(undo, &back);
            Ok(())
        }
        _ => Err(code("unknown_op")),
    }
}

/// Mute / unmute. Undo: the old mute state, then a move back to the old container, the
/// "needs you" flag and an unread mark when the mute took them away.
async fn mute(s: &AppState, ids: &[Id], on: bool, undo: &mut Vec<Op>) -> AppResult<()> {
    let (mut mutes, mut moves, mut needs, mut unread) = (vec![], vec![], vec![], vec![]);
    let r = async {
        for id in parse_ids(ids)? {
            let before = snap(s, id).await?;
            if !state_routes::mute_core(s, id, on).await? {
                return Err(AppError::not_found("thread not found"));
            }
            let now = snap(s, id).await?;
            // The state right after the undo's mute op (muting archives, reads, unflags).
            let (c, nd, ur) = if before.muted != on {
                group(
                    &mut mutes,
                    Op::Mute {
                        ids: one(id),
                        on: before.muted,
                    },
                );
                if before.muted {
                    (Container::Done, false, 0)
                } else {
                    (now.container, now.needs, now.unread)
                }
            } else {
                (now.container, now.needs, now.unread)
            };
            if c != before.container {
                move_back(&mut moves, &[(id, before.container)]);
            }
            if nd != before.needs {
                group(
                    &mut needs,
                    Op::Needs {
                        ids: one(id),
                        on: before.needs,
                    },
                );
            }
            if before.unread > 0 && ur == 0 {
                match unread.first_mut() {
                    Some(Op::Unread { ids }) => ids.push(id.to_string()),
                    _ => unread.push(Op::Unread { ids: one(id) }),
                }
            }
        }
        Ok(())
    }
    .await;
    undo.extend(mutes);
    undo.extend(moves);
    undo.extend(needs);
    undo.extend(unread);
    r
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

async fn label(
    s: &AppState,
    ids: &[Id],
    add: &[String],
    remove: &[String],
    undo: &mut Vec<Op>,
) -> AppResult<()> {
    let dev = s.cfg.dev.label.clone();
    let trim = |v: &[String]| -> AppResult<Vec<String>> {
        v.iter()
            .map(|l| {
                let l = l.trim();
                if label_ok(l, &dev) {
                    Ok(l.to_string())
                } else {
                    Err(code("bad_label"))
                }
            })
            .collect()
    };
    let (add, remove) = (trim(add)?, trim(remove)?);
    for id in parse_ids(ids)? {
        prior(s, id).await?;
        let before = labels_of(s, id).await?;
        let eff = Effects {
            add_labels: add
                .iter()
                .filter(|l| !before.contains(l))
                .cloned()
                .collect(),
            remove_labels: remove
                .iter()
                .filter(|l| before.contains(l))
                .cloned()
                .collect(),
            ..Default::default()
        };
        if eff.add_labels.is_empty() && eff.remove_labels.is_empty() {
            continue;
        }
        if apply_bulk(s, vec![id], eff).await?.threads == 0 {
            return Err(AppError::not_found("thread not found"));
        }
        let after = labels_of(s, id).await?;
        let added: Vec<String> = after
            .iter()
            .filter(|l| !before.contains(l))
            .cloned()
            .collect();
        let removed: Vec<String> = before
            .iter()
            .filter(|l| !after.contains(l))
            .cloned()
            .collect();
        if !added.is_empty() || !removed.is_empty() {
            group(
                undo,
                Op::Label {
                    ids: one(id),
                    add: sorted(removed),
                    remove: sorted(added),
                },
            );
        }
    }
    Ok(())
}

fn project_err(e: ProjectError) -> AppError {
    match e {
        ProjectError::Invalid(_) => code("bad_project"),
        ProjectError::Exists | ProjectError::ReadOnly => conflict("conflict"),
        ProjectError::NotFound => AppError::not_found("no such project"),
        ProjectError::Db(e) => e.into(),
    }
}

async fn project(
    s: &AppState,
    ids: &[Id],
    add: &[String],
    remove: &[String],
    undo: &mut Vec<Op>,
) -> AppResult<()> {
    let ids = parse_ids(ids)?;
    let (add, remove) = (add.to_vec(), remove.to_vec());
    // Resolve names first (add creates missing projects); a nested one is read-only.
    let (add, remove) =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let now = now_unix();
            let mut a = Vec::new();
            for raw in &add {
                match projects::resolve(&tx, raw, true, now) {
                    Ok(n) => a.push(n),
                    Err(ProjectError::Db(e)) => return Err(e),
                    Err(e) => return Ok(Err(e)),
                }
            }
            let mut r = Vec::new();
            for raw in &remove {
                if let Some(n) = projects::find(&tx, raw)? {
                    r.push(n);
                }
            }
            if a.iter().chain(&r).any(|n| !projects::editable(n)) {
                return Ok(Err(ProjectError::ReadOnly));
            }
            tx.commit()?;
            Ok(Ok((a, r)))
        })
        .await
        .map_err(queue_failed)?
        .map_err(project_err)?;
    for id in ids {
        let (a, r) = (add.clone(), remove.clone());
        let changed =
            s.db.call(move |c| {
                if threads::get_thread(c, id)?.is_none() {
                    return Ok(None);
                }
                let tx = c.transaction()?;
                let now = now_unix();
                let (mut added, mut removed) = (Vec::new(), Vec::new());
                for n in a {
                    if projects::set_thread(&tx, id, &n, true, now)? {
                        added.push(n);
                    }
                }
                for n in r {
                    if projects::set_thread(&tx, id, &n, false, now)? {
                        removed.push(n);
                    }
                }
                tx.commit()?;
                Ok(Some((added, removed)))
            })
            .await
            .map_err(queue_failed)?
            .ok_or_else(|| AppError::not_found("thread not found"))?;
        let (added, removed) = changed;
        if !added.is_empty() || !removed.is_empty() {
            let _ = s.imap_tx.try_send(crate::imap::ImapCommand::Wake);
            notify(s, &[id]);
            group(
                undo,
                Op::Project {
                    ids: one(id),
                    add: sorted(removed),
                    remove: sorted(added),
                },
            );
        }
    }
    Ok(())
}

/// The valid `YYYY-MM-DD` schedule date among `labels`.
fn date_in(labels: &[String]) -> Option<String> {
    labels.iter().find_map(|l| da::date_of(l))
}

async fn delete_after(
    s: &AppState,
    ids: &[Id],
    days: i64,
    restore: Option<&str>,
    undo: &mut Vec<Op>,
) -> AppResult<()> {
    let mode = match restore {
        Some(d) => {
            let label = format!("{}{d}", da::PREFIX);
            if da::parse(&label).is_none() {
                return Err(code("bad_date"));
            }
            Mode::Restore(label)
        }
        None if days == 0 => Mode::Cancel(None),
        None if (1..=MAX_DAYS).contains(&days) => {
            Mode::Schedule(u32::try_from(days).map_err(|_| code("bad_days"))?)
        }
        None => return Err(code("bad_days")),
    };
    let (mut dates, mut moves) = (Vec::new(), Vec::new());
    let r = async {
        for id in parse_ids(ids)? {
            let (c, _) = prior(s, id).await?;
            let before = labels_of(s, id).await?;
            if dar::apply(s, vec![id], mode.clone()).await?.is_empty() {
                return Err(AppError::not_found("thread not found"));
            }
            let after = labels_of(s, id).await?;
            let sched = |l: &Vec<String>| -> Vec<String> {
                sorted(
                    l.iter()
                        .filter(|x| da::is_schedule_label(x))
                        .cloned()
                        .collect(),
                )
            };
            if sched(&before) != sched(&after) {
                group(
                    &mut dates,
                    Op::DeleteAfter {
                        ids: one(id),
                        days: 0,
                        restore: date_in(&before),
                    },
                );
            }
            let (now_c, _) = prior(s, id).await?;
            if now_c != c {
                move_back(&mut moves, &[(id, c)]);
            }
        }
        Ok(())
    }
    .await;
    undo.extend(dates);
    undo.extend(moves);
    r
}

/// Not spam: a thread reported here comes back (undo window); a message of Gmail's spam
/// snapshot (by message or thread id) is moved to the inbox. Undo is `spam`.
async fn not_spam(s: &AppState, id: i64, undo: &mut Vec<Op>) -> AppResult<()> {
    let reported: Option<bool> =
        s.db.call(move |c| {
            use rusqlite::OptionalExtension;
            Ok(c.query_row(
                "SELECT trashed_at IS NOT NULL AND trash_dest = 'junk' FROM threads
                 WHERE gm_thrid = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?)
        })
        .await?;
    if reported == Some(true) {
        match untrash_clearing(s, id).await? {
            Untrash::Restored => {
                let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: id });
                group(undo, Op::Spam { ids: one(id) });
                return Ok(());
            }
            // The junk move already ran: the mail is in Gmail's spam snapshot, so the
            // snapshot path below moves it back.
            Untrash::Committed => {}
            Untrash::NotFound => return Err(AppError::not_found("thread not found")),
        }
    }
    let rows: Vec<(i64, i64)> =
        s.db.call(move |c| {
            Ok(wf::list_spam(c)?
                .into_iter()
                .filter(|r| r.gm_msgid == id || r.gm_thrid == id)
                .map(|r| (r.gm_msgid, r.gm_thrid))
                .collect())
        })
        .await?;
    if rows.is_empty() {
        // A thread that is not spam: nothing to do.
        return match reported {
            Some(_) => Ok(()),
            None => Err(AppError::not_found("thread not found")),
        };
    }
    for (msg, thr) in rows {
        spam_core(s, msg, SpamAction::NotSpam).await?;
        // `spam` works on stored threads only: mail known only from Gmail's snapshot gets
        // no undo (it can be reported again once sync has stored it).
        if reported == Some(false) {
            group(undo, Op::Spam { ids: one(thr) });
        }
    }
    Ok(())
}
