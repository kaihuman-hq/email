//! Agent audit log (r2 D12): one row per call or OAuth event, ids and short summaries only
//! (never bodies, tokens or secrets). Kept 90 days.

use rusqlite::{Connection, params};

use super::contract::AuditRow;
use crate::db::DbResult;

pub const KEEP_SECS: i64 = 90 * 86_400;
const CAP: usize = 200;

fn cap(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(CAP).collect()
}

/// Insert one row (and drop rows older than 90 days). An error must fail the call.
pub fn write(conn: &Connection, row: &AuditRow, now: i64) -> DbResult<()> {
    conn.execute(
        "INSERT INTO agent_audit (at, grant_id, ip, event, args, result, items, bytes)
         VALUES (?1, nullif(?2, ''), ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            now,
            row.grant,
            row.ip.map(|i| i.to_string()),
            cap(row.event),
            cap(row.args),
            cap(row.result),
            row.items,
            row.bytes
        ],
    )?;
    conn.execute("DELETE FROM agent_audit WHERE at < ?1", [now - KEEP_SECS])?;
    Ok(())
}

/// Shorthand for an event without a tool call.
pub fn event(conn: &Connection, grant: &str, event: &str, result: &str, now: i64) -> DbResult<()> {
    write(
        conn,
        &AuditRow {
            grant,
            ip: None,
            event,
            args: "",
            result,
            items: 0,
            bytes: 0,
        },
        now,
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub at: i64,
    pub grant_id: Option<String>,
    pub ip: Option<String>,
    pub event: String,
    pub args: String,
    pub result: String,
    pub items: i64,
    pub bytes: i64,
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub grant: Option<String>,
    pub event: Option<String>,
    /// `[from, to)` unix range (one UTC day).
    pub day: Option<(i64, i64)>,
}

/// Newest first, at most `limit` rows.
pub fn list(conn: &Connection, f: &Filter, limit: i64) -> DbResult<Vec<Entry>> {
    let (from, to) = f.day.unwrap_or((i64::MIN, i64::MAX));
    let mut st = conn.prepare(
        "SELECT at, grant_id, ip, event, args, result, items, bytes FROM agent_audit
         WHERE (?1 IS NULL OR grant_id = ?1) AND (?2 IS NULL OR event = ?2)
           AND at >= ?3 AND at < ?4
         ORDER BY at DESC, id DESC LIMIT ?5",
    )?;
    let rows = st
        .query_map(params![f.grant, f.event, from, to, limit], |r| {
            Ok(Entry {
                at: r.get(0)?,
                grant_id: r.get(1)?,
                ip: r.get(2)?,
                event: r.get(3)?,
                args: r.get(4)?,
                result: r.get(5)?,
                items: r.get(6)?,
                bytes: r.get(7)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// Distinct event names (filter options).
pub fn events(conn: &Connection) -> DbResult<Vec<String>> {
    let mut st = conn.prepare("SELECT DISTINCT event FROM agent_audit ORDER BY event LIMIT 100")?;
    let rows = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_caps_filters_and_prunes() {
        let db = crate::db::Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let long = "x".repeat(500);
            write(
                c,
                &AuditRow {
                    grant: "g1",
                    ip: "10.0.0.1".parse().ok(),
                    event: "search_mail",
                    args: &long,
                    result: "ok\u{1b}[31m",
                    items: 3,
                    bytes: 10,
                },
                1_000,
            )?;
            event(c, "g2", "consent", "ok", 2_000)?;
            event(c, "", "pause", "on", 3_000)?;
            let all = list(c, &Filter::default(), 10)?;
            assert_eq!(all.len(), 3);
            assert_eq!(all[0].grant_id, None);
            assert_eq!(all[2].args.len(), 200);
            assert_eq!(all[2].result, "ok[31m");
            assert_eq!(all[2].ip.as_deref(), Some("10.0.0.1"));
            let g = Filter {
                grant: Some("g2".into()),
                ..Default::default()
            };
            assert_eq!(list(c, &g, 10)?.len(), 1);
            let d = Filter {
                day: Some((0, 1_500)),
                ..Default::default()
            };
            assert_eq!(list(c, &d, 10)?.len(), 1);
            // Rows older than 90 days go: only the one at 1_000.
            event(c, "g3", "x", "", 1_500 + KEEP_SECS)?;
            assert_eq!(list(c, &Filter::default(), 10)?.len(), 3);
            Ok(())
        })
        .unwrap();
    }
}
