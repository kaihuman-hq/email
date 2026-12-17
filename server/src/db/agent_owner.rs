//! Owner side of agent drafts (plan WP-C "Owner UI"): read one draft with its client name, count
//! them for the sidebar, and find recipients the owner never sent to. Agents never call this.

use rusqlite::{Connection, OptionalExtension, params};

use super::{DbResult, stats};

/// An agent draft as the composer opens it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    pub key: String,
    pub body: String,
    /// JSON object text (to, cc, subject, from, thread).
    pub fields: String,
    /// Name of the grant that wrote it.
    pub client: String,
    pub send_requested_at: Option<i64>,
}

/// `key` while it is still an agent draft (an edited one is the owner's and returns `None`).
pub fn get(conn: &Connection, key: &str) -> DbResult<Option<Open>> {
    Ok(conn
        .query_row(
            "SELECT d.key, d.body, d.fields, COALESCE(g.name, 'an agent'), d.send_requested_at
             FROM drafts d LEFT JOIN agent_grants g ON g.id = d.grant_id
             WHERE d.key = ?1 AND d.origin = 'agent'",
            params![key],
            |r| {
                Ok(Open {
                    key: r.get(0)?,
                    body: r.get(1)?,
                    fields: r.get(2)?,
                    client: r.get(3)?,
                    send_requested_at: r.get(4)?,
                })
            },
        )
        .optional()?)
}

/// Agent drafts waiting for the owner (sidebar entry).
pub fn count(conn: &Connection) -> DbResult<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM drafts WHERE origin = 'agent'",
        [],
        |r| r.get(0),
    )?)
}

/// The addresses of `addrs` (lowercased, deduplicated, order kept) the owner never sent a mail to
/// (`contacts.sent = 0` or no row). `me` = own addresses for the contacts aggregate.
pub fn first_contacts(conn: &Connection, me: &[String], addrs: &[String]) -> DbResult<Vec<String>> {
    stats::ensure(conn, me)?;
    let mut out: Vec<String> = Vec::new();
    for a in addrs {
        let a = a.trim().to_ascii_lowercase();
        if a.is_empty() || out.contains(&a) {
            continue;
        }
        let sent: i64 = conn
            .query_row("SELECT sent FROM contacts WHERE email = ?1", [&a], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or(0);
        if sent == 0 {
            out.push(a);
        }
    }
    Ok(out)
}
