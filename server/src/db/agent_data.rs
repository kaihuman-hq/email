//! Storage of the agent API (migration 044): agent drafts, idempotency keys, day counters.
//!
//! Agent drafts live in `drafts` with `origin = 'agent'` and `grant_id`; every query here names
//! both, so a grant never sees a draft of another grant or of the owner. Keys are
//! `agent:<grant id>:<n>`. The owner adopts a draft by saving it in the web app
//! (`drafts::put` clears the origin).

use rusqlite::{Connection, OptionalExtension, params};

use super::DbResult;

/// Drafts per grant.
pub const MAX_DRAFTS: i64 = 50;
/// Body bytes per draft.
pub const MAX_BODY: usize = 64 * 1024;
/// Send requests waiting for the owner, per grant.
pub const MAX_PENDING: i64 = 10;
/// Send requests per day, per grant.
pub const SEND_DAY_MAX: i64 = 30;
/// How long an idempotency key is kept (seconds).
pub const IDEM_TTL: i64 = 24 * 3600;

const DAY: i64 = 86_400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentDraft {
    pub key: String,
    pub body: String,
    pub fields: String,
    pub updated_at: i64,
    pub rev: i64,
    pub send_requested_at: Option<i64>,
}

/// What a key presented by a grant is.
#[derive(Debug, PartialEq, Eq)]
pub enum KeyKind {
    /// Well formed and the grant's own.
    Own,
    /// Well formed, another grant's.
    Other,
    /// Not an agent draft key (owner keys, odd characters, too long).
    Invalid,
}

pub fn key_for(grant: &str, n: i64) -> String {
    format!("agent:{grant}:{n}")
}

/// `agent:<hex>:<digits>`, at most 80 bytes; nothing else passes.
pub fn key_kind(grant: &str, key: &str) -> KeyKind {
    if key.len() > 80 {
        return KeyKind::Invalid;
    }
    let mut p = key.split(':');
    let (Some("agent"), Some(g), Some(n), None) = (p.next(), p.next(), p.next(), p.next()) else {
        return KeyKind::Invalid;
    };
    let hex = !g.is_empty() && g.len() <= 32 && g.bytes().all(|b| b.is_ascii_hexdigit());
    let num = !n.is_empty() && n.len() <= 9 && n.bytes().all(|b| b.is_ascii_digit());
    if !hex || !num {
        KeyKind::Invalid
    } else if g == grant {
        KeyKind::Own
    } else {
        KeyKind::Other
    }
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<AgentDraft> {
    Ok(AgentDraft {
        key: r.get(0)?,
        body: r.get(1)?,
        fields: r.get(2)?,
        updated_at: r.get(3)?,
        rev: r.get(4)?,
        send_requested_at: r.get(5)?,
    })
}

const COLS: &str = "key, body, fields, updated_at, rev, send_requested_at";

pub fn list(conn: &Connection, grant: &str) -> DbResult<Vec<AgentDraft>> {
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM drafts WHERE origin = 'agent' AND grant_id = ?1
         ORDER BY updated_at DESC, key LIMIT ?2"
    ))?;
    let rows = st.query_map(params![grant, MAX_DRAFTS], row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(conn: &Connection, grant: &str, key: &str) -> DbResult<Option<AgentDraft>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {COLS} FROM drafts WHERE key = ?1 AND origin = 'agent' AND grant_id = ?2"
            ),
            params![key, grant],
            row,
        )
        .optional()?)
}

pub fn count(conn: &Connection, grant: &str) -> DbResult<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM drafts WHERE origin = 'agent' AND grant_id = ?1",
        [grant],
        |r| r.get(0),
    )?)
}

/// Send requests the owner has not yet dealt with (a web edit or send clears the flag).
pub fn pending(conn: &Connection, grant: &str) -> DbResult<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM drafts WHERE origin = 'agent' AND grant_id = ?1
           AND send_requested_at IS NOT NULL",
        [grant],
        |r| r.get(0),
    )?)
}

/// New draft; the caller checked [`count`] and the sizes. Returns the key.
pub fn insert(
    conn: &Connection,
    grant: &str,
    body: &str,
    fields: &str,
    now: i64,
) -> DbResult<String> {
    let n = bump(conn, grant, 0, "seq")?;
    let key = key_for(grant, n);
    conn.execute(
        "INSERT INTO drafts (key, body, fields, updated_at, rev, saved_at, origin, grant_id)
         VALUES (?1, ?2, ?3, ?4, 1, ?5, 'agent', ?6)",
        params![key, body, fields, now * 1000, now, grant],
    )?;
    Ok(key)
}

/// Replace text and fields of an own agent draft; a changed draft is no longer a send request.
pub fn update(
    conn: &Connection,
    grant: &str,
    key: &str,
    body: &str,
    fields: &str,
    now: i64,
) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE drafts SET body = ?3, fields = ?4, updated_at = ?5, saved_at = ?6, rev = rev + 1,
           send_requested_at = NULL
         WHERE key = ?1 AND origin = 'agent' AND grant_id = ?2",
        params![key, grant, body, fields, now * 1000, now],
    )? > 0)
}

pub fn delete(conn: &Connection, grant: &str, key: &str) -> DbResult<bool> {
    Ok(conn.execute(
        "DELETE FROM drafts WHERE key = ?1 AND origin = 'agent' AND grant_id = ?2",
        params![key, grant],
    )? > 0)
}

/// Flag an own agent draft as "send requested"; false when it is not (or no longer) the grant's.
/// Writes nothing else: the owner sends from the composer.
pub fn flag_send(conn: &Connection, grant: &str, key: &str, now: i64) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE drafts SET send_requested_at = ?3
         WHERE key = ?1 AND origin = 'agent' AND grant_id = ?2",
        params![key, grant, now],
    )? > 0)
}

// ---------- day counters ----------

/// +1 on `(grant, day, class)`; the new value.
pub fn bump(conn: &Connection, grant: &str, day: i64, class: &str) -> DbResult<i64> {
    Ok(conn.query_row(
        "INSERT INTO agent_day (grant_id, day, class, n) VALUES (?1, ?2, ?3, 1)
         ON CONFLICT(grant_id, day, class) DO UPDATE SET n = n + 1 RETURNING n",
        params![grant, day, class],
        |r| r.get(0),
    )?)
}

pub fn day_of(now: i64) -> i64 {
    now.div_euclid(DAY) + 1
}

/// Count of `class` today (UTC). Day 0 is reserved for sequences.
pub fn today(conn: &Connection, grant: &str, class: &str, now: i64) -> DbResult<i64> {
    Ok(conn
        .query_row(
            "SELECT n FROM agent_day WHERE grant_id = ?1 AND day = ?2 AND class = ?3",
            params![grant, day_of(now), class],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

pub fn bump_today(conn: &Connection, grant: &str, class: &str, now: i64) -> DbResult<i64> {
    bump(conn, grant, day_of(now), class)
}

// ---------- idempotency ----------

#[derive(Debug, PartialEq, Eq)]
pub struct IdemRow {
    pub tool: String,
    pub args_hash: String,
    pub result: String,
}

/// Stored answer for `key`, unless older than [`IDEM_TTL`] (then the row is dropped).
pub fn idem_get(conn: &Connection, grant: &str, key: &str, now: i64) -> DbResult<Option<IdemRow>> {
    conn.execute(
        "DELETE FROM agent_idem WHERE grant_id = ?1 AND key = ?2 AND at <= ?3",
        params![grant, key, now - IDEM_TTL],
    )?;
    Ok(conn
        .query_row(
            "SELECT tool, args_hash, result FROM agent_idem WHERE grant_id = ?1 AND key = ?2",
            params![grant, key],
            |r| {
                Ok(IdemRow {
                    tool: r.get(0)?,
                    args_hash: r.get(1)?,
                    result: r.get(2)?,
                })
            },
        )
        .optional()?)
}

/// Drops idempotency rows older than [`IDEM_TTL`] (runs on every write; the table stays small).
fn prune_idem(conn: &Connection, now: i64) -> DbResult<()> {
    conn.execute("DELETE FROM agent_idem WHERE at <= ?1", [now - IDEM_TTL])?;
    Ok(())
}

pub fn idem_put(
    conn: &Connection,
    grant: &str,
    key: &str,
    row: &IdemRow,
    now: i64,
) -> DbResult<()> {
    prune_idem(conn, now)?;
    conn.execute(
        "INSERT OR REPLACE INTO agent_idem (grant_id, key, tool, args_hash, result, at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![grant, key, row.tool, row.args_hash, row.result, now],
    )?;
    Ok(())
}

// ---- read helpers of the mail tools ---------------------------------------------------

/// A thread that exists and is not in the trash (spam leaves the thread table the same way).
pub fn live_thread(
    conn: &Connection,
    gm_thrid: i64,
) -> DbResult<Option<super::threads::ThreadRow>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {} FROM threads t WHERE t.gm_thrid = ?1 AND t.trashed_at IS NULL",
                super::threads::THREAD_COLS
            ),
            [gm_thrid],
            super::threads::ThreadRow::from_row,
        )
        .optional()?)
}

/// The subset of `ids` that is live, in the order given.
pub fn live_ids(conn: &Connection, ids: &[i64]) -> DbResult<Vec<i64>> {
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if live_thread(conn, *id)?.is_some() {
            out.push(*id);
        }
    }
    Ok(out)
}

pub fn message(conn: &Connection, gm_msgid: i64) -> DbResult<Option<super::threads::MessageRow>> {
    Ok(conn
        .query_row(
            "SELECT * FROM messages WHERE gm_msgid = ?1",
            [gm_msgid],
            super::threads::MessageRow::from_row,
        )
        .optional()?)
}

/// What the owner's history says about one sender address.
#[derive(Debug, Clone, Copy, Default)]
pub struct SenderFacts {
    /// Messages received from the address (trashed ones not counted).
    pub n: i64,
    pub bulk: bool,
    /// The owner has written to the address at least once.
    pub written_to: bool,
}

pub fn sender_facts(conn: &Connection, addr: &str, me: &[String]) -> DbResult<SenderFacts> {
    super::stats::ensure(conn, me)?;
    let addr = addr.trim().to_ascii_lowercase();
    if addr.is_empty() {
        return Ok(SenderFacts::default());
    }
    let n = super::sender_counts::counts(conn, &[addr.as_str()])?
        .get(&addr)
        .copied()
        .unwrap_or(0);
    let bulk = conn
        .query_row(
            "SELECT bulk FROM sender_stats WHERE addr = ?1",
            [&addr],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .unwrap_or(0)
        != 0;
    let sent = conn
        .query_row("SELECT sent FROM contacts WHERE email = ?1", [&addr], |r| {
            r.get::<_, i64>(0)
        })
        .optional()?
        .unwrap_or(0);
    Ok(SenderFacts {
        n,
        bulk,
        written_to: sent > 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let g = "0123456789abcdef";
        assert_eq!(key_kind(g, &key_for(g, 3)), KeyKind::Own);
        assert_eq!(key_kind(g, "agent:fedcba9876543210:3"), KeyKind::Other);
        for bad in [
            "new",
            "123",
            "resend:5",
            "new:7",
            "agent:0123456789abcdef:3:4",
            "agent:0123456789abcdef:",
            "agent::3",
            "agent:0123456789abcdef:%33",
            "agent:0123456789abcdef:..",
            "agent:../x:3",
            &format!("agent:{g}:{}", "9".repeat(80)),
        ] {
            assert_eq!(key_kind(g, bad), KeyKind::Invalid, "{bad}");
        }
    }
}
