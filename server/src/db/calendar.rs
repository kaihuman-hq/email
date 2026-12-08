//! Calendar storage (migration 022): the connected account with its sealed refresh token, a read
//! cache of expanded Google events, and the fetch windows that say which ranges are cached.

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::DbResult;
use crate::calendar::model::{Attendee, Event};

/// The connected Google account. `token` is the sealed refresh token (never plaintext).
#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    pub email: String,
    pub token: Vec<u8>,
    pub nonce: Vec<u8>,
    pub scope: String,
    pub tz: String,
    pub connected_at: i64,
}

// Not derived: keep the sealed bytes out of logs.
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("email", &self.email)
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}

pub fn account_get(conn: &Connection) -> DbResult<Option<Account>> {
    Ok(conn
        .query_row(
            "SELECT email, token, nonce, scope, tz, connected_at FROM cal_account WHERE id = 1",
            [],
            |r| {
                Ok(Account {
                    email: r.get(0)?,
                    token: r.get(1)?,
                    nonce: r.get(2)?,
                    scope: r.get(3)?,
                    tz: r.get(4)?,
                    connected_at: r.get(5)?,
                })
            },
        )
        .optional()?)
}

pub fn account_put(conn: &Connection, a: &Account) -> DbResult<()> {
    conn.execute(
        "INSERT OR REPLACE INTO cal_account (id, email, token, nonce, scope, tz, connected_at)
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)",
        params![a.email, a.token, a.nonce, a.scope, a.tz, a.connected_at],
    )?;
    Ok(())
}

pub fn account_delete(conn: &Connection) -> DbResult<()> {
    conn.execute("DELETE FROM cal_account", [])?;
    Ok(())
}

const COLS: &str =
    "id, etag, recurring_id, ical_uid, all_day, start_ts, end_ts, start_date, end_date,
    tz, status, summary, location, description, html_link, meet_link, organizer, is_organizer,
    my_status, attendees, rrule, color";

fn from_row(r: &Row) -> rusqlite::Result<Event> {
    let attendees: String = r.get(19)?;
    let rrule: String = r.get(20)?;
    Ok(Event {
        id: r.get(0)?,
        etag: r.get(1)?,
        recurring_id: r.get(2)?,
        ical_uid: r.get(3)?,
        all_day: r.get(4)?,
        start_ts: r.get(5)?,
        end_ts: r.get(6)?,
        start_date: r.get(7)?,
        end_date: r.get(8)?,
        tz: r.get(9)?,
        status: r.get(10)?,
        summary: r.get(11)?,
        location: r.get(12)?,
        description: r.get(13)?,
        html_link: r.get(14)?,
        meet_link: r.get(15)?,
        organizer: r.get(16)?,
        is_organizer: r.get(17)?,
        my_status: r.get(18)?,
        attendees: serde_json::from_str::<Vec<Attendee>>(&attendees).unwrap_or_default(),
        rrule: rrule
            .split('\n')
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect(),
        color: r.get(21)?,
    })
}

/// Insert or replace one event.
pub fn event_upsert(conn: &Connection, e: &Event, fetched_at: i64) -> DbResult<()> {
    conn.execute(
        &format!(
            "INSERT OR REPLACE INTO cal_events ({COLS}, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                     ?18, ?19, ?20, ?21, ?22, ?23)"
        ),
        params![
            e.id,
            e.etag,
            e.recurring_id,
            e.ical_uid,
            e.all_day,
            e.start_ts,
            e.end_ts,
            e.start_date,
            e.end_date,
            e.tz,
            e.status,
            e.summary,
            e.location,
            e.description,
            e.html_link,
            e.meet_link,
            e.organizer,
            e.is_organizer,
            e.my_status,
            serde_json::to_string(&e.attendees)?,
            e.rrule.join("\n"),
            e.color,
            fetched_at
        ],
    )?;
    Ok(())
}

/// Replace the cached events starting in `[from, to)` by `events`, in one transaction, and
/// record the window.
pub fn replace_window(
    conn: &mut Connection,
    from: i64,
    to: i64,
    events: &[Event],
    fetched_at: i64,
) -> DbResult<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM cal_events WHERE start_ts >= ?1 AND start_ts < ?2",
        [from, to],
    )?;
    for e in events {
        event_upsert(&tx, e, fetched_at)?;
    }
    window_put(&tx, from, to, fetched_at)?;
    tx.commit()?;
    Ok(())
}

/// Events overlapping `[from, to)`, by start.
pub fn events_range(conn: &Connection, from: i64, to: i64) -> DbResult<Vec<Event>> {
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM cal_events
         WHERE start_ts < ?2 AND MAX(end_ts, start_ts + 1) > ?1
         ORDER BY start_ts, end_ts DESC, id"
    ))?;
    let rows = st.query_map([from, to], from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn event_get(conn: &Connection, id: &str) -> DbResult<Option<Event>> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLS} FROM cal_events WHERE id = ?1"),
            [id],
            from_row,
        )
        .optional()?)
}

/// Cached event id per iCalendar UID (earliest instance wins for series).
pub fn ids_by_uid(
    conn: &Connection,
    uids: &[String],
) -> DbResult<std::collections::HashMap<String, String>> {
    let mut out = std::collections::HashMap::new();
    let mut st = conn.prepare_cached(
        "SELECT id FROM cal_events WHERE ical_uid = ?1 AND status != 'cancelled'
         ORDER BY start_ts LIMIT 1",
    )?;
    for u in uids {
        if let Some(id) = st.query_row([u], |r| r.get::<_, String>(0)).optional()? {
            out.insert(u.clone(), id);
        }
    }
    Ok(out)
}

pub fn event_delete(conn: &Connection, id: &str) -> DbResult<()> {
    conn.execute("DELETE FROM cal_events WHERE id = ?1", [id])?;
    Ok(())
}

/// When the window `[from, to)` was last fetched.
pub fn window_get(conn: &Connection, from: i64, to: i64) -> DbResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT fetched_at FROM cal_windows WHERE from_ts = ?1 AND to_ts = ?2",
            [from, to],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn window_put(conn: &Connection, from: i64, to: i64, fetched_at: i64) -> DbResult<()> {
    conn.execute(
        "INSERT OR REPLACE INTO cal_windows (from_ts, to_ts, fetched_at) VALUES (?1, ?2, ?3)",
        [from, to, fetched_at],
    )?;
    Ok(())
}

/// Forget every window that ends after `ts` (they refetch on the next read).
pub fn windows_delete_from(conn: &Connection, ts: i64) -> DbResult<()> {
    conn.execute("DELETE FROM cal_windows WHERE to_ts > ?1", [ts])?;
    Ok(())
}

/// Drop all cached events and windows (disconnect); the account row is separate.
pub fn clear_cache(conn: &Connection) -> DbResult<()> {
    conn.execute_batch("DELETE FROM cal_events; DELETE FROM cal_windows;")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::seal;
    use crate::db::Db;

    fn ev(id: &str, start: i64, end: i64) -> Event {
        Event {
            id: id.into(),
            etag: "\"e\"".into(),
            recurring_id: None,
            ical_uid: format!("{id}@google.com"),
            all_day: false,
            start_ts: start,
            end_ts: end,
            start_date: None,
            end_date: None,
            tz: "Europe/Berlin".into(),
            status: "confirmed".into(),
            summary: format!("Event {id}"),
            location: String::new(),
            description: String::new(),
            html_link: String::new(),
            meet_link: String::new(),
            organizer: "me@example.com".into(),
            is_organizer: true,
            my_status: String::new(),
            attendees: vec![Attendee {
                email: "a@example.com".into(),
                name: "A".into(),
                status: "accepted".into(),
                optional: false,
                me: false,
            }],
            rrule: vec!["RRULE:FREQ=DAILY".into()],
            color: String::new(),
        }
    }

    #[test]
    fn migration_applies() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            for t in ["cal_account", "cal_events", "cal_windows"] {
                c.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| {
                    r.get::<_, i64>(0)
                })?;
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn sealed_token_is_not_plaintext_in_the_column() {
        let db = Db::open_in_memory().unwrap();
        let (nonce, token) = seal::seal("key", b"fake-refresh-token-value");
        db.with_conn(|c| {
            assert!(account_get(c)?.is_none());
            account_put(
                c,
                &Account {
                    email: "me@example.com".into(),
                    token,
                    nonce,
                    scope: "s".into(),
                    tz: String::new(),
                    connected_at: 5,
                },
            )?;
            let raw: Vec<u8> = c.query_row("SELECT token FROM cal_account", [], |r| r.get(0))?;
            assert!(!raw.windows(7).any(|w| w == b"refresh"));
            let a = account_get(c)?.unwrap();
            assert_eq!(
                seal::open("key", &a.nonce, &a.token).unwrap(),
                b"fake-refresh-token-value"
            );
            assert!(!format!("{a:?}").contains("token"));
            account_delete(c)?;
            assert!(account_get(c)?.is_none());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn range_get_delete_and_round_trip() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            event_upsert(c, &ev("b", 200, 300), 1)?;
            event_upsert(c, &ev("a", 100, 150), 1)?;
            event_upsert(c, &ev("z", 50, 60), 1)?;
            let ids = |from, to| -> DbResult<Vec<String>> {
                Ok(events_range(c, from, to)?
                    .into_iter()
                    .map(|e| e.id)
                    .collect())
            };
            assert_eq!(ids(0, 1000)?, ["z", "a", "b"]);
            assert_eq!(ids(120, 250)?, ["a", "b"], "overlap, not containment");
            assert_eq!(ids(150, 200)?, Vec::<String>::new(), "end is exclusive");
            assert_eq!(event_get(c, "a")?.unwrap(), ev("a", 100, 150));
            event_delete(c, "a")?;
            assert!(event_get(c, "a")?.is_none());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn replace_window_and_invalidate() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            event_upsert(c, &ev("old", 110, 120), 1)?;
            event_upsert(c, &ev("keep", 500, 510), 1)?;
            replace_window(c, 100, 200, &[ev("new", 130, 140)], 9)?;
            let ids: Vec<_> = events_range(c, 0, 1000)?
                .into_iter()
                .map(|e| e.id)
                .collect();
            assert_eq!(ids, ["new", "keep"]);
            assert_eq!(window_get(c, 100, 200)?, Some(9));
            window_put(c, 200, 300, 9)?;
            windows_delete_from(c, 150)?;
            assert_eq!(window_get(c, 100, 200)?, None, "ends after 150");
            assert_eq!(window_get(c, 200, 300)?, None);
            window_put(c, 0, 100, 9)?;
            windows_delete_from(c, 100)?;
            assert_eq!(window_get(c, 0, 100)?, Some(9), "ends at 100: untouched");
            clear_cache(c)?;
            assert!(events_range(c, 0, 1000)?.is_empty());
            assert_eq!(window_get(c, 0, 100)?, None);
            Ok(())
        })
        .unwrap();
    }
}
