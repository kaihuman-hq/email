//! Sweep from the store: candidate threads, stack heads, proposals, rule hints, keeps, setup.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};

use super::pure::{self, Ctx, Newest, Th};
use super::{Action, Batch, RuleAct, RuleHint, SECONDS_PER_BATCH, Setup, Source, Sweep};
use crate::db::thread_state::TODO_LABEL;
use crate::db::{DbResult, delete_log, prefs, triage_log};
use crate::workflow::notice::Kind;
use crate::workflow::{Facts, Headers};
use crate::zero::suggest;

/// `app_kv` marker: the setup card was answered.
pub const SETUP_MARKER: &str = "sweep_setup";
/// `app_kv` key prefix of a kept (skipped) batch: value `<utc day>:<max thread id>`.
pub const KEEP_PREFIX: &str = "sweep_keep:";

fn own(me: &[String], a: &str) -> bool {
    me.iter().any(|m| m.eq_ignore_ascii_case(a.trim()))
}

/// Live threads Sweep may batch: open containers and to-dos; not set aside, not snoozed.
fn candidates(conn: &Connection, me: &[String]) -> DbResult<Vec<Th>> {
    let mut st = conn.prepare(
        "SELECT t.gm_thrid, t.container, t.subject, t.last_message_at, t.unread_count,
                t.group_key, t.group_title, t.notice_kind,
                EXISTS(SELECT 1 FROM thread_labels l WHERE l.gm_thrid = t.gm_thrid
                       AND l.label = ?1)
         FROM threads t
         WHERE t.trashed_at IS NULL AND t.pinned = 0 AND t.snoozed_until IS NULL
           AND (t.container IN ('needs-answer', 'feed', 'paper-trail')
                OR t.gm_thrid IN (SELECT gm_thrid FROM thread_labels WHERE label = ?1))",
    )?;
    let mut ths: Vec<Th> = st
        .query_map([TODO_LABEL], |r| {
            Ok(Th {
                id: r.get(0)?,
                container: r.get(1)?,
                subject: r.get(2)?,
                at: r.get(3)?,
                unread: r.get(4)?,
                group: r.get::<_, Option<String>>(5)?.filter(|g| !g.is_empty()),
                group_title: r.get(6)?,
                kind: r
                    .get::<_, Option<String>>(7)?
                    .as_deref()
                    .and_then(Kind::parse),
                todo: r.get(8)?,
                ..Th::default()
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut msgs = conn.prepare_cached(
        "SELECT from_addr, from_name, subject, headers_json FROM messages WHERE gm_thrid = ?1
         ORDER BY received_at DESC, id DESC",
    )?;
    for t in &mut ths {
        let mut rows = msgs.query([t.id])?;
        while let Some(r) = rows.next()? {
            let from: String = r.get(0)?;
            if from.trim().is_empty() || own(me, &from) {
                continue;
            }
            let subject: String = r.get(2)?;
            let headers: Headers =
                serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default();
            let f = Facts {
                from_addr: &from,
                subject: &subject,
                body: "",
                headers: &headers,
                bulk_hint: false,
            };
            t.automated = t.kind.is_some() || crate::workflow::is_automated(&f) || f.is_bulk();
            t.unsub = headers.contains_key("list-unsubscribe");
            t.from = from.trim().to_lowercase();
            t.name = r.get(1)?;
            t.subject = subject;
            break;
        }
    }
    Ok(ths)
}

/// Newest live thread of each stack among `ths` (any container).
fn newest(conn: &Connection, ths: &[Th]) -> DbResult<HashMap<String, Newest>> {
    let mut out = HashMap::new();
    let mut st = conn.prepare_cached(
        "SELECT t.gm_thrid, t.last_message_at, t.notice_kind,
                (SELECT subject FROM messages m WHERE m.gm_thrid = t.gm_thrid
                 ORDER BY received_at DESC, id DESC LIMIT 1)
         FROM threads t WHERE t.group_key = ?1 AND t.trashed_at IS NULL
         ORDER BY t.last_message_at DESC, t.gm_thrid DESC LIMIT 1",
    )?;
    for g in ths
        .iter()
        .filter(|t| t.kind.is_some())
        .filter_map(|t| t.group.as_ref())
    {
        if out.contains_key(g) {
            continue;
        }
        let n = st
            .query_row([g], |r| {
                Ok(Newest {
                    id: r.get(0)?,
                    at: r.get(1)?,
                    kind: r
                        .get::<_, Option<String>>(2)?
                        .as_deref()
                        .and_then(Kind::parse),
                    subject: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                })
            })
            .optional()?;
        if let Some(n) = n {
            out.insert(g.clone(), n);
        }
    }
    Ok(out)
}

fn kv(conn: &Connection, key: &str) -> DbResult<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM app_kv WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?)
}

/// Highest thread id of a batch (a new thread joining raises it).
pub fn max_id(b: &Batch) -> i64 {
    b.ids
        .iter()
        .filter_map(|i| i.parse().ok())
        .max()
        .unwrap_or(0)
}

/// Record a keep of `b` for today.
pub fn keep(conn: &Connection, b: &Batch, now: i64) -> DbResult<()> {
    conn.execute(
        "INSERT OR REPLACE INTO app_kv (key, value) VALUES (?1, ?2)",
        params![
            format!("{KEEP_PREFIX}{}", b.id),
            format!("{}:{}", now.div_euclid(86_400), max_id(b))
        ],
    )?;
    Ok(())
}

/// Drop a keep (undo).
pub fn unkeep(conn: &Connection, batch: &str) -> DbResult<()> {
    conn.execute(
        "DELETE FROM app_kv WHERE key = ?1",
        [format!("{KEEP_PREFIX}{batch}")],
    )?;
    Ok(())
}

/// Kept today and no new thread since.
fn kept(conn: &Connection, b: &Batch, now: i64) -> DbResult<bool> {
    let Some(v) = kv(conn, &format!("{KEEP_PREFIX}{}", b.id))? else {
        return Ok(false);
    };
    let Some((d, m)) = v.split_once(':') else {
        return Ok(false);
    };
    Ok(d.parse::<i64>().ok() == Some(now.div_euclid(86_400))
        && m.parse::<i64>().is_ok_and(|m| max_id(b) <= m))
}

fn rule_act(a: &suggest::SuggestAction) -> Option<RuleAct> {
    Some(match a.id.as_str() {
        "delete" => RuleAct::Delete,
        "delete_after" => RuleAct::DeleteAfter {
            days: a.days.unwrap_or(7),
        },
        "archive" => RuleAct::Archive,
        "move" => RuleAct::Move {
            container: a.to.clone().unwrap_or_else(|| "paper-trail".into()),
        },
        _ => return None,
    })
}

/// "+ rule" of a notice / feed batch: a learned suggestion over its bar, else (notice batches
/// moving to Feed) a plain "always send to Feed". None when silenced or a rule exists.
fn rule_hint(conn: &Connection, b: &Batch, now: i64, me: &[String]) -> DbResult<Option<RuleHint>> {
    if !matches!(b.source, Source::Notice | Source::Feed) {
        return Ok(None);
    }
    let Some((_, key)) = b.id.split_once(':') else {
        return Ok(None);
    };
    let key = key.to_string();
    if triage_log::silenced(conn, &key, now)? {
        return Ok(None);
    }
    let stats = triage_log::collect(conn, now, me, Some(std::slice::from_ref(&key)), &[])?;
    if let Some(s) = stats.iter().find_map(|(st, _)| suggest::score(st, now))
        && let Some(action) = s.actions.first().and_then(rule_act)
    {
        return Ok(Some(RuleHint {
            key,
            text: s.text,
            action,
        }));
    }
    let smart = crate::db::smart_rules::list(conn)?;
    if b.suggest.action != Action::Move
        || stats.iter().any(|(st, _)| st.has_rule || st.answered)
        || triage_log::has_rule(conn, &key, &smart)?
    {
        return Ok(None);
    }
    let to = b.suggest.to.clone().unwrap_or_else(|| "feed".into());
    Ok(Some(RuleHint {
        text: format!("Always send {} to Feed", b.title),
        key,
        action: RuleAct::Move { container: to },
    }))
}

/// Every batch with rule hints; kept batches only when `hidden`.
pub fn all(conn: &Connection, now: i64, me: &[String], hidden: bool) -> DbResult<Vec<Batch>> {
    let ths = candidates(conn, me)?;
    let props: Vec<i64> = ths
        .iter()
        .filter(|t| t.automated && t.unread > 0)
        .map(|t| t.id)
        .collect();
    let cx = Ctx {
        now,
        wrote: delete_log::wrote_to(conn, me)?,
        proposed: delete_log::propose(conn, me, &props, now)?
            .into_keys()
            .collect(),
        newest: newest(conn, &ths)?,
        swept: triage_log::swept(conn, now)?,
    };
    let mut out = Vec::new();
    for mut b in pure::assemble(&ths, &cx) {
        if !hidden && kept(conn, &b, now)? {
            continue;
        }
        b.rule = rule_hint(conn, &b, now, me)?;
        out.push(b);
    }
    Ok(out)
}

/// Setup cards still to offer.
fn setup(conn: &Connection) -> DbResult<Setup> {
    if kv(conn, SETUP_MARKER)?.is_some() {
        return Ok(Setup::default());
    }
    let notices: bool = conn
        .query_row(
            "SELECT 1 FROM threads WHERE notice_kind IS NOT NULL AND trashed_at IS NULL LIMIT 1",
            [],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    let p = prefs::load(conn)?;
    Ok(Setup {
        notice_rules: notices,
        feed_expire: p.feed_expire_days == "0" && p.records_expire_days == "0",
    })
}

/// The Sweep view.
pub fn sweep(conn: &Connection, now: i64, me: &[String]) -> DbResult<Sweep> {
    let batches = all(conn, now, me, false)?;
    let total = batches.iter().map(|b| b.count).sum();
    Ok(Sweep {
        est_seconds: batches.len() as i64 * SECONDS_PER_BATCH,
        total,
        setup: setup(conn)?,
        batches,
    })
}
