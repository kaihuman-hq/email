//! Home view queries (WP-B, `docs/plans/home-rules-plan.md`): heat map of received mail per local
//! day, a report for a range of local days, rule runs (reads `rule_runs`, migration 038) and the
//! arrival chart (`arrival_hours`, migration 039). Actions (Done / deleted / spam) come from
//! `action_hours` (migration 040). The server has no time zone: callers pass the browser's
//! `tzo` (`Date.getTimezoneOffset()`, local = UTC - tzo minutes) and local day numbers
//! (`(unix - tzo * 60).div_euclid(86_400)`). "Received" = mail not from my own addresses.

use rusqlite::{Connection, params};

use super::DbResult;

/// Local day number of a unix time.
pub fn local_day(ts: i64, tzo: i64) -> i64 {
    (ts - tzo * 60).div_euclid(86_400)
}

/// Unix time where local day `day` starts.
pub fn day_start(day: i64, tzo: i64) -> i64 {
    day * 86_400 + tzo * 60
}

fn me_json(me: &[String]) -> String {
    let v: Vec<String> = me.iter().map(|m| m.trim().to_lowercase()).collect();
    serde_json::to_string(&v).unwrap_or_else(|_| "[]".into())
}

/// Received mail per local day for days `first..=last` (index 0 = `first`).
pub fn heat(
    conn: &Connection,
    me: &[String],
    tzo: i64,
    first: i64,
    last: i64,
) -> DbResult<Vec<i64>> {
    let n = (last - first + 1).max(0) as usize;
    let mut out = vec![0; n];
    let mut st = conn.prepare_cached(
        "SELECT (received_at - ?3 * 60) / 86400, COUNT(*) FROM messages INDEXED BY idx_messages_received
         WHERE received_at >= ?1 AND received_at < ?2
           AND lower(from_addr) NOT IN (SELECT value FROM json_each(?4))
         GROUP BY 1",
    )?;
    let rows = st.query_map(
        params![
            day_start(first, tzo),
            day_start(last + 1, tzo),
            tzo,
            me_json(me)
        ],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
    )?;
    for r in rows {
        let (d, c) = r?;
        if let Some(slot) = usize::try_from(d - first).ok().and_then(|i| out.get_mut(i)) {
            *slot += c;
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sender {
    pub addr: String,
    pub name: String,
    pub n: i64,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub received: i64,
    pub sent: i64,
    pub rules: i64,
    pub archived: i64,
    pub deleted: i64,
    pub spam: i64,
    pub senders: i64,
    /// Local hour with the most received mail, and its count (none without mail).
    pub busiest: Option<(i64, i64)>,
    /// Top senders, most mail first (at most [`TOP_ALL`]).
    pub top: Vec<Sender>,
}

/// Senders listed under "Show all".
pub const TOP_ALL: i64 = 50;

/// Report for `[start, end)` (unix seconds); `tzo` only picks the busiest local hour.
pub fn report(
    conn: &Connection,
    me: &[String],
    tzo: i64,
    start: i64,
    end: i64,
) -> DbResult<Report> {
    let me = me_json(me);
    let mut r = Report::default();
    (r.received, r.sent, r.senders) = conn.query_row(
        "SELECT COALESCE(SUM(NOT mine), 0), COALESCE(SUM(mine), 0),
                COUNT(DISTINCT CASE WHEN NOT mine THEN lower(from_addr) END)
         FROM (SELECT from_addr, lower(from_addr) IN (SELECT value FROM json_each(?3)) AS mine
               FROM messages INDEXED BY idx_messages_received
               WHERE received_at >= ?1 AND received_at < ?2)",
        params![start, end, me],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )?;
    r.rules = conn.query_row(
        "SELECT COUNT(*) FROM rule_runs WHERE at >= ?1 AND at < ?2",
        params![start, end],
        |x| x.get(0),
    )?;
    {
        let mut st = conn.prepare_cached(
            "SELECT kind, SUM(n) FROM action_hours WHERE hour >= ?1 AND hour < ?2 GROUP BY kind",
        )?;
        let rows = st.query_map(params![start.div_euclid(3600), end.div_euclid(3600)], |x| {
            Ok((x.get::<_, String>(0)?, x.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (k, n) = row?;
            match k.as_str() {
                "archived" => r.archived = n,
                "deleted" => r.deleted = n,
                "spam" => r.spam = n,
                _ => {}
            }
        }
    }
    r.busiest = conn
        .query_row(
            "SELECT ((received_at - ?3 * 60) % 86400 + 86400) % 86400 / 3600 AS h, COUNT(*) AS c
             FROM messages INDEXED BY idx_messages_received
             WHERE received_at >= ?1 AND received_at < ?2
               AND lower(from_addr) NOT IN (SELECT value FROM json_each(?4))
             GROUP BY h ORDER BY c DESC, h LIMIT 1",
            params![start, end, tzo, me],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            e => Err(e),
        })?;
    let mut st = conn.prepare_cached(
        "SELECT lower(from_addr), MAX(from_name), COUNT(*) AS c FROM messages INDEXED BY idx_messages_received
         WHERE received_at >= ?1 AND received_at < ?2 AND from_addr != ''
           AND lower(from_addr) NOT IN (SELECT value FROM json_each(?3))
         GROUP BY 1 ORDER BY c DESC, 1 LIMIT ?4",
    )?;
    r.top = st
        .query_map(params![start, end, me, TOP_ALL], |x| {
            Ok(Sender {
                addr: x.get(0)?,
                name: x.get(1)?,
                n: x.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(r)
}

/// Threads in Needs answer now (not trashed).
pub fn needs_answer_open(conn: &Connection) -> DbResult<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM threads WHERE container = 'needs-answer' AND trashed_at IS NULL",
        [],
        |x| x.get(0),
    )?)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub at: i64,
    pub source: String,
    pub gm_thrid: i64,
    pub from_addr: String,
    pub subject: String,
    pub actions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RuleGroup {
    pub rule_id: i64,
    pub name: String,
    pub total: i64,
    pub last_at: i64,
    /// Action words of the newest run ("label: Bills", "done").
    pub actions: Vec<String>,
    /// Newest runs first, at most [`RUNS_PER_RULE`].
    pub runs: Vec<Run>,
}

pub const RUNS_PER_RULE: usize = 25;

/// Readable words for a `rule_runs.actions` JSON array (strings or `{"type": .., "label": ..}`
/// objects; anything else is shown as its JSON).
pub fn action_words(json: &str) -> Vec<String> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(json)
    else {
        return Vec::new();
    };
    items
        .iter()
        .map(|v| match v {
            serde_json::Value::String(s) => s.replace('_', " "),
            serde_json::Value::Object(o) => {
                let kind = o
                    .get("type")
                    .or_else(|| o.get("kind"))
                    .or_else(|| o.get("action"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("action")
                    .replace('_', " ");
                let arg = ["label", "container", "value", "to"]
                    .iter()
                    .find_map(|k| o.get(*k).and_then(|x| x.as_str()));
                match arg {
                    Some(a) => format!("{kind}: {a}"),
                    None => kind,
                }
            }
            other => other.to_string(),
        })
        .collect()
}

/// Rule runs in `[start, end)` grouped by rule, busiest rule first.
pub fn rule_groups(conn: &Connection, start: i64, end: i64) -> DbResult<Vec<RuleGroup>> {
    let mut groups: Vec<RuleGroup> = Vec::new();
    let mut st = conn.prepare_cached(
        "SELECT rule_id, rule_name, at, source, gm_thrid, from_addr, subject, actions
         FROM rule_runs WHERE at >= ?1 AND at < ?2 ORDER BY at DESC, id DESC",
    )?;
    let rows = st.query_map(params![start, end], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, String>(1)?,
            Run {
                at: x.get(2)?,
                source: x.get(3)?,
                gm_thrid: x.get(4)?,
                from_addr: x.get(5)?,
                subject: x.get(6)?,
                actions: action_words(&x.get::<_, String>(7)?),
            },
        ))
    })?;
    for row in rows {
        let (id, name, run) = row?;
        let g = match groups.iter().position(|g| g.rule_id == id) {
            Some(i) => &mut groups[i],
            None => {
                groups.push(RuleGroup {
                    rule_id: id,
                    name,
                    total: 0,
                    last_at: run.at,
                    actions: run.actions.clone(),
                    runs: Vec::new(),
                });
                groups.last_mut().expect("pushed")
            }
        };
        g.total += 1;
        if g.runs.len() < RUNS_PER_RULE {
            g.runs.push(run);
        }
    }
    groups.sort_by(|a, b| b.total.cmp(&a.total).then(b.last_at.cmp(&a.last_at)));
    Ok(groups)
}

/// Arrival chart range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Range {
    /// Last 24 hours, one bar per hour (the current hour last).
    Day,
    /// Last 7 local days, one bar per day (today last).
    Week,
    /// Last 28 local days.
    Month,
}

impl Range {
    pub const ALL: [Range; 3] = [Range::Day, Range::Week, Range::Month];
    pub fn key(self) -> &'static str {
        match self {
            Range::Day => "24h",
            Range::Week => "7d",
            Range::Month => "4w",
        }
    }
}

/// Bars of the arrival chart: `(start unix time of the bucket, mail)`, oldest first.
pub fn arrivals(conn: &Connection, range: Range, now: i64, tzo: i64) -> DbResult<Vec<(i64, i64)>> {
    let hour_now = now.div_euclid(3600);
    let (buckets, from): (Vec<i64>, i64) = match range {
        Range::Day => {
            let v: Vec<i64> = (hour_now - 23..=hour_now).map(|h| h * 3600).collect();
            let f = v[0];
            (v, f)
        }
        Range::Week | Range::Month => {
            let days = if range == Range::Week { 7 } else { 28 };
            let today = local_day(now, tzo);
            let v: Vec<i64> = (today - days + 1..=today)
                .map(|d| day_start(d, tzo))
                .collect();
            let f = v[0];
            (v, f)
        }
    };
    let mut out: Vec<(i64, i64)> = buckets.iter().map(|b| (*b, 0)).collect();
    let mut st =
        conn.prepare_cached("SELECT hour, n FROM arrival_hours WHERE hour >= ?1 AND hour <= ?2")?;
    let rows = st.query_map(params![from.div_euclid(3600), hour_now], |x| {
        Ok((x.get::<_, i64>(0)?, x.get::<_, i64>(1)?))
    })?;
    for row in rows {
        let (h, n) = row?;
        let t = h * 3600;
        // Last bucket that starts at or before the hour (half-hour zones: the hour's start).
        if let Some(i) = out.iter().rposition(|(b, _)| *b <= t) {
            out[i].1 += n;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    const DAY: i64 = 86_400;
    // 2026-12-10 00:00 UTC.
    const T0: i64 = 1_796_860_800;

    fn msg(c: &Connection, id: i64, from: &str, at: i64) {
        c.execute(
            "INSERT OR IGNORE INTO threads (gm_thrid, subject, snippet, last_message_at, unread_count, container)
             VALUES (?1, 's', '', ?2, 0, 'feed')",
            params![id, at],
        )
        .unwrap();
        c.execute(
            "INSERT INTO messages (gm_msgid, gm_thrid, imap_uid, message_id_header, from_addr, from_name, to_addrs, subject, body_text, received_at)
             VALUES (?1, ?1, ?1, ?2, ?3, 'N', '[]', 's', '', ?4)",
            params![id, format!("<{id}@x>"), from, at],
        )
        .unwrap();
    }

    fn me() -> Vec<String> {
        vec!["Me@Example.com".into()]
    }

    #[test]
    fn heat_counts_received_mail_per_local_day() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            msg(c, 1, "a@x.com", T0 + 3600); // 01:00 UTC
            msg(c, 2, "a@x.com", T0 + 23 * 3600); // 23:00 UTC
            msg(c, 3, "me@example.com", T0 + 3600); // mine: not counted
            msg(c, 4, "b@x.com", T0 - 3600); // day before
            let d = local_day(T0, 0);
            assert_eq!(heat(c, &me(), 0, d - 1, d + 1)?, vec![1, 2, 0]);
            // UTC+2 (tzo -120): 23:00 UTC is 01:00 next local day.
            assert_eq!(heat(c, &me(), -120, d - 1, d + 1)?, vec![0, 2, 1]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn report_counts_mail_senders_actions_and_rules() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            msg(c, 1, "a@x.com", T0 + 9 * 3600);
            msg(c, 2, "A@x.com", T0 + 9 * 3600 + 60);
            msg(c, 3, "b@x.com", T0 + 14 * 3600);
            msg(c, 4, "me@example.com", T0 + 10 * 3600);
            msg(c, 5, "c@x.com", T0 + DAY + 10); // outside
            c.execute(
                "INSERT INTO action_hours (hour, kind, n) VALUES (?1, 'archived', 3), (?1, 'spam', 1), (?2, 'deleted', 9)",
                params![(T0 + 3600) / 3600, (T0 + DAY) / 3600],
            )?;
            c.execute(
                "INSERT INTO rule_runs (at, rule_id, rule_name, source, gm_thrid) VALUES (?1, 1, 'r', 'ingest', 1)",
                [T0 + 5],
            )?;
            let r = report(c, &me(), 0, T0, T0 + DAY)?;
            assert_eq!((r.received, r.sent, r.senders, r.rules), (3, 1, 2, 1));
            assert_eq!((r.archived, r.deleted, r.spam), (3, 0, 1));
            assert_eq!(r.busiest, Some((9, 2)));
            assert_eq!(r.top[0], Sender { addr: "a@x.com".into(), name: "N".into(), n: 2 });
            assert_eq!(r.top.len(), 2);
            // Busiest hour in local time (UTC+1).
            assert_eq!(report(c, &me(), -60, T0, T0 + DAY)?.busiest, Some((10, 2)));
            let empty = report(c, &me(), 0, T0 + 5 * DAY, T0 + 6 * DAY)?;
            assert_eq!((empty.received, empty.busiest), (0, None));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn rule_groups_group_by_rule_busiest_first() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            for (i, (rule, at)) in [(1, 10), (2, 20), (2, 30), (1, 5000 * DAY)].iter().enumerate() {
                c.execute(
                    "INSERT INTO rule_runs (at, rule_id, rule_name, source, gm_thrid, subject, actions)
                     VALUES (?1, ?2, ?3, 'ingest', ?4, 'sub', '[\"done\",{\"type\":\"add_label\",\"label\":\"Bills\"}]')",
                    params![T0 + at, rule, format!("rule {rule}"), i as i64],
                )?;
            }
            let g = rule_groups(c, T0, T0 + DAY)?;
            assert_eq!(g.len(), 2);
            assert_eq!((g[0].rule_id, g[0].total, g[0].last_at), (2, 2, T0 + 30));
            assert_eq!(g[0].runs[0].at, T0 + 30);
            assert_eq!(g[0].actions, vec!["done".to_string(), "add label: Bills".into()]);
            assert_eq!(g[1].total, 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn arrival_trigger_counts_recent_mail_and_chart_buckets_it() {
        let db = Db::open_in_memory().unwrap();
        // Mid-hour, so `now - 60` stays in the current hour bucket whatever the clock says.
        let now = crate::db::now_unix() / 3600 * 3600 + 1800;
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO app_kv (key, value) VALUES ('stats_me', '[\"me@example.com\"]')",
                [],
            )?;
            msg(c, 1, "a@x.com", now - 60);
            msg(c, 2, "a@x.com", now - 3 * 3600);
            msg(c, 3, "Me@Example.com", now - 60); // mine
            msg(c, 4, "a@x.com", now - 40 * DAY); // too old for the table
            let n: i64 = c.query_row("SELECT SUM(n) FROM arrival_hours", [], |r| r.get(0))?;
            assert_eq!(n, 2);
            let day = arrivals(c, Range::Day, now, 0)?;
            assert_eq!(day.len(), 24);
            assert_eq!(day[23].1, 1);
            assert_eq!(day.iter().map(|b| b.1).sum::<i64>(), 2);
            let week = arrivals(c, Range::Week, now, 0)?;
            assert_eq!(week.len(), 7);
            assert_eq!(week.iter().map(|b| b.1).sum::<i64>(), 2);
            assert_eq!(arrivals(c, Range::Month, now, 0)?.len(), 28);
            // Pruned: a row older than 28 days goes on the next insert.
            c.execute(
                "INSERT INTO arrival_hours (hour, n) VALUES (?1, 5)",
                [(now - 30 * DAY) / 3600],
            )?;
            msg(c, 5, "a@x.com", now - 10);
            let old: i64 = c.query_row(
                "SELECT COUNT(*) FROM arrival_hours WHERE hour < ?1",
                [(now - 29 * DAY) / 3600],
                |r| r.get(0),
            )?;
            assert_eq!(old, 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn action_triggers_count_done_delete_spam_and_undo() {
        let db = Db::open_in_memory().unwrap();
        let now = crate::db::now_unix();
        db.with_conn(|c| {
            for id in 1..=3 {
                msg(c, id, "a@x.com", now - DAY);
            }
            let sum = |c: &Connection, k: &str| -> i64 {
                c.query_row(
                    "SELECT COALESCE(SUM(n), 0) FROM action_hours WHERE kind = ?1",
                    [k],
                    |r| r.get(0),
                )
                .unwrap()
            };
            c.execute(
                "UPDATE threads SET container = 'done' WHERE gm_thrid IN (1, 2)",
                [],
            )?;
            assert_eq!(sum(c, "archived"), 2);
            c.execute(
                "UPDATE threads SET container = 'feed' WHERE gm_thrid = 2",
                [],
            )?;
            assert_eq!(sum(c, "archived"), 1);
            c.execute(
                "UPDATE threads SET trashed_at = ?1 WHERE gm_thrid = 3",
                [now],
            )?;
            c.execute(
                "UPDATE threads SET trashed_at = ?1, trash_dest = 'junk' WHERE gm_thrid = 2",
                [now],
            )?;
            assert_eq!((sum(c, "deleted"), sum(c, "spam")), (1, 1));
            c.execute(
                "UPDATE threads SET trashed_at = NULL, trash_dest = NULL WHERE gm_thrid = 3",
                [],
            )?;
            assert_eq!(sum(c, "deleted"), 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn action_words_reads_strings_and_objects() {
        assert_eq!(
            action_words(r#"["move_to_done",{"kind":"label","label":"X"},{"type":"mark_read"},3]"#),
            vec!["move to done", "label: X", "mark read", "3"]
        );
        assert!(action_words("nope").is_empty());
    }
}
