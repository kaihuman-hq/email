//! Log of smart-rule executions (table `rule_runs`, migration 038), kept 14 days.
//! Written by ingest and by "apply to existing mail"; read by the rule log page and Home.

use std::sync::atomic::{AtomicI64, Ordering};

use rusqlite::{Connection, params};
use serde::Serialize;

use super::DbResult;
use crate::workflow::smart::Action;

/// Rows older than this many seconds are pruned.
pub const KEEP_SECS: i64 = 14 * 86_400;
const PRUNE_EVERY: i64 = 3_600;

#[derive(Debug, Clone, Serialize)]
pub struct Run {
    pub id: i64,
    pub at: i64,
    pub rule_id: i64,
    pub rule_name: String,
    pub source: String,
    pub gm_thrid: i64,
    pub gm_msgid: Option<i64>,
    pub from_addr: String,
    pub subject: String,
    pub actions: Vec<Action>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RuleCount {
    pub rule_id: i64,
    pub rule_name: String,
    pub n: i64,
}

/// What to filter `list` / `counts_by_rule` by (`since` inclusive, `until` exclusive).
#[derive(Debug, Clone, Copy, Default)]
pub struct Range {
    pub since: i64,
    pub until: i64,
}

/// Log one hit. The rule name is copied from `smart_rules` (empty when the rule is gone).
#[allow(clippy::too_many_arguments)]
pub fn insert(
    conn: &Connection,
    at: i64,
    rule_id: i64,
    source: &str,
    gm_thrid: i64,
    gm_msgid: Option<i64>,
    from_addr: &str,
    subject: &str,
    actions: &[Action],
) -> DbResult<()> {
    let actions = serde_json::to_string(actions).unwrap_or_else(|_| "[]".into());
    conn.execute(
        "INSERT INTO rule_runs (at, rule_id, rule_name, source, gm_thrid, gm_msgid, from_addr, subject, actions)
         VALUES (?1, ?2, COALESCE((SELECT name FROM smart_rules WHERE id = ?2), ''), ?3, ?4, ?5, ?6, ?7, ?8)",
        params![at, rule_id, source, gm_thrid, gm_msgid, from_addr, subject, actions],
    )?;
    Ok(())
}

/// Newest first. `rule_id` narrows to one rule.
pub fn list(
    conn: &Connection,
    range: Range,
    rule_id: Option<i64>,
    limit: i64,
    offset: i64,
) -> DbResult<Vec<Run>> {
    let mut stmt = conn.prepare(
        "SELECT id, at, rule_id, rule_name, source, gm_thrid, gm_msgid, from_addr, subject, actions
         FROM rule_runs
         WHERE at >= ?1 AND at < ?2 AND (?3 IS NULL OR rule_id = ?3)
         ORDER BY at DESC, id DESC LIMIT ?4 OFFSET ?5",
    )?;
    let rows = stmt.query_map(
        params![range.since, range.until, rule_id, limit, offset],
        |r| {
            Ok(Run {
                id: r.get(0)?,
                at: r.get(1)?,
                rule_id: r.get(2)?,
                rule_name: r.get(3)?,
                source: r.get(4)?,
                gm_thrid: r.get(5)?,
                gm_msgid: r.get(6)?,
                from_addr: r.get(7)?,
                subject: r.get(8)?,
                actions: serde_json::from_str(&r.get::<_, String>(9)?).unwrap_or_default(),
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Hits per rule in the range, most active first (name = the newest logged one).
pub fn counts_by_rule(conn: &Connection, range: Range) -> DbResult<Vec<RuleCount>> {
    let mut stmt = conn.prepare(
        "SELECT rule_id, (SELECT rule_name FROM rule_runs x WHERE x.rule_id = r.rule_id
                          ORDER BY x.at DESC, x.id DESC LIMIT 1), COUNT(*)
         FROM rule_runs r WHERE at >= ?1 AND at < ?2
         GROUP BY rule_id ORDER BY COUNT(*) DESC, rule_id",
    )?;
    let rows = stmt.query_map(params![range.since, range.until], |r| {
        Ok(RuleCount {
            rule_id: r.get(0)?,
            rule_name: r.get(1)?,
            n: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Total hits in the range.
pub fn count(conn: &Connection, range: Range) -> DbResult<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM rule_runs WHERE at >= ?1 AND at < ?2",
        params![range.since, range.until],
        |r| r.get(0),
    )?)
}

/// Delete rows older than 14 days; returns how many.
pub fn prune(conn: &Connection, now: i64) -> DbResult<usize> {
    Ok(conn.execute("DELETE FROM rule_runs WHERE at < ?1", [now - KEEP_SECS])?)
}

static LAST_PRUNE: AtomicI64 = AtomicI64::new(0);

/// [`prune`] at most once an hour per process (cheap: indexed range delete).
pub fn prune_if_due(conn: &Connection, now: i64) -> DbResult<usize> {
    let last = LAST_PRUNE.load(Ordering::Relaxed);
    if now - last < PRUNE_EVERY {
        return Ok(0);
    }
    LAST_PRUNE.store(now, Ordering::Relaxed);
    prune(conn, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    const DAY: i64 = 86_400;

    #[test]
    fn insert_list_count_prune() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO smart_rules (id, name, enabled, position, conditions_json, actions_json, created_at, updated_at)
                 VALUES (7, 'News', 1, 1, '{}', '[]', 0, 0)",
                [],
            )?;
            let now = 100 * DAY;
            let a = [Action::Archive];
            insert(c, now - 20 * DAY, 7, "ingest", 1, Some(10), "old@x.example", "old", &a)?;
            insert(c, now - 2 * DAY, 7, "ingest", 2, Some(11), "a@x.example", "A", &a)?;
            insert(c, now - 1, 7, "apply", 3, None, "b@x.example", "B", &a)?;
            insert(c, now - 1, 9, "ingest", 4, Some(12), "c@x.example", "C", &[])?;
            let all = Range { since: 0, until: now + 1 };
            assert_eq!(count(c, all)?, 4);
            let rows = list(c, all, None, 10, 0)?;
            assert_eq!(rows.len(), 4);
            assert_eq!(rows[0].subject, "C"); // same `at`, newest id first
            assert_eq!(rows[1].rule_name, "News");
            assert_eq!(rows[1].actions, vec![Action::Archive]);
            assert_eq!(rows[3].gm_msgid, Some(10));
            assert_eq!(rows[0].rule_name, ""); // rule 9 does not exist
            let only = list(c, all, Some(7), 10, 1)?;
            assert_eq!(only.len(), 2);
            let day = Range { since: now - DAY, until: now + 1 };
            assert_eq!(count(c, day)?, 2);
            let by = counts_by_rule(c, all)?;
            assert_eq!(by[0], RuleCount { rule_id: 7, rule_name: "News".into(), n: 3 });
            assert_eq!(by[1].rule_id, 9);
            assert_eq!(prune(c, now)?, 1);
            assert_eq!(count(c, all)?, 3);
            Ok(())
        })
        .unwrap();
    }
}
