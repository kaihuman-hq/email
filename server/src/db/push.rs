//! Web Push storage: subscriptions, pending notes (read by the service worker after an empty
//! push) and the `app_kv` settings table.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::DbResult;

pub const NOTE_MAX_AGE_SECS: i64 = 600;
pub const NOTE_KEEP_SECS: i64 = 86_400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscription {
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    pub id: i64,
    pub created_at: i64,
    pub thrid: Option<i64>,
    pub title: String,
    pub body: String,
    /// In-app target of a tap (`#sweep`) for notes without a thread.
    pub url: Option<&'static str>,
}

pub fn kv_get(c: &Connection, key: &str) -> DbResult<Option<String>> {
    Ok(
        c.query_row("SELECT value FROM app_kv WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?,
    )
}

pub fn kv_set(c: &Connection, key: &str, value: &str) -> DbResult<()> {
    c.execute(
        "INSERT INTO app_kv(key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn upsert_subscription(c: &Connection, s: &Subscription, now: i64) -> DbResult<()> {
    c.execute(
        "INSERT INTO push_subscriptions(endpoint, p256dh, auth, created_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(endpoint) DO UPDATE SET p256dh = excluded.p256dh, auth = excluded.auth",
        params![s.endpoint, s.p256dh, s.auth, now],
    )?;
    Ok(())
}

pub fn delete_subscription(c: &Connection, endpoint: &str) -> DbResult<bool> {
    Ok(c.execute(
        "DELETE FROM push_subscriptions WHERE endpoint = ?1",
        [endpoint],
    )? > 0)
}

pub fn list_subscriptions(c: &Connection) -> DbResult<Vec<Subscription>> {
    let mut st =
        c.prepare("SELECT endpoint, p256dh, auth FROM push_subscriptions ORDER BY created_at")?;
    let rows = st.query_map([], |r| {
        Ok(Subscription {
            endpoint: r.get(0)?,
            p256dh: r.get(1)?,
            auth: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn count_subscriptions(c: &Connection) -> DbResult<i64> {
    Ok(c.query_row("SELECT COUNT(*) FROM push_subscriptions", [], |r| r.get(0))?)
}

pub fn mark_ok(c: &Connection, endpoint: &str, now: i64) -> DbResult<()> {
    c.execute(
        "UPDATE push_subscriptions SET last_ok_at = ?2, last_error = NULL WHERE endpoint = ?1",
        params![endpoint, now],
    )?;
    Ok(())
}

pub fn mark_error(c: &Connection, endpoint: &str, err: &str) -> DbResult<()> {
    c.execute(
        "UPDATE push_subscriptions SET last_error = ?2 WHERE endpoint = ?1",
        params![endpoint, err],
    )?;
    Ok(())
}

pub fn add_note(
    c: &Connection,
    now: i64,
    thrid: Option<i64>,
    title: &str,
    body: &str,
) -> DbResult<i64> {
    c.execute(
        "INSERT INTO push_notes(created_at, gm_thrid, title, body) VALUES (?1, ?2, ?3, ?4)",
        params![now, thrid, title, body],
    )?;
    Ok(c.last_insert_rowid())
}

/// Notes newer than `since` and at most 10 minutes old, newest first, max 5.
pub fn pending_notes(c: &Connection, since: i64, now: i64) -> DbResult<Vec<Note>> {
    let min = since.max(now - NOTE_MAX_AGE_SECS);
    let mut st = c.prepare(
        "SELECT id, created_at, gm_thrid, title, body FROM push_notes
         WHERE created_at > ?1 ORDER BY created_at DESC, id DESC LIMIT 5",
    )?;
    let rows = st.query_map([min], |r| {
        let title: String = r.get(3)?;
        let thrid: Option<i64> = r.get(2)?;
        Ok(Note {
            id: r.get(0)?,
            created_at: r.get(1)?,
            url: (thrid.is_none() && title.starts_with("Sweep:")).then_some("#sweep"),
            thrid,
            title,
            body: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn prune_notes(c: &Connection, now: i64) -> DbResult<usize> {
    Ok(c.execute(
        "DELETE FROM push_notes WHERE created_at < ?1",
        [now - NOTE_KEEP_SECS],
    )?)
}
