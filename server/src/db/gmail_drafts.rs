//! Gmail copies of server drafts (fix WP-2, migration 028): `gmail_drafts` (one row per draft
//! key) and `gmail_drafts_trash` (old copies to remove). Filled in by the IMAP worker.

use rusqlite::{Connection, OptionalExtension, params};

use super::DbResult;

/// The draft `key` is gone (sent, discarded, capped): its Gmail copy, if any, goes to the trash
/// list and the mirror row is dropped. Call inside the caller's transaction.
pub fn forget(conn: &Connection, key: &str) -> DbResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO gmail_drafts_trash (message_id)
         SELECT message_id FROM gmail_drafts WHERE key = ?1 AND message_id IS NOT NULL",
        params![key],
    )?;
    conn.execute("DELETE FROM gmail_drafts WHERE key = ?1", params![key])?;
    // A queued APPEND of the old text must not run (revs restart at 1 for a recreated key).
    // It may already have landed before its row was deleted: trash that copy too (a no-op
    // when none is found).
    conn.execute(
        "INSERT OR IGNORE INTO gmail_drafts_trash (message_id)
         SELECT json_extract(job, '$.message_id') FROM imap_jobs
         WHERE key = 'draft:' || ?1 AND json_extract(job, '$.message_id') IS NOT NULL",
        params![key],
    )?;
    conn.execute(
        "DELETE FROM imap_jobs WHERE key = 'draft:' || ?1",
        params![key],
    )?;
    Ok(())
}

/// A draft must sit this long unchanged before it is mirrored (typing saves every ~2 s).
pub const QUIET_SECS: i64 = 30;
/// Jobs per pass: the mirror never holds up the queue or sending for long.
pub const MAX_JOBS: usize = 10;
/// Tries before a job is parked: it then retries once a day (`PARKED_SECS`) instead of never.
pub const MAX_TRIES: i64 = 5;
/// While any draft exists the worker leaves IDLE at least this often (a PUT sends no Wake).
pub const WATCH_SECS: i64 = 60;
const PARKED_SECS: i64 = 86_400;

/// One piece of mirror work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    /// APPEND the draft `key` as it was at `rev`.
    Append {
        key: String,
        rev: i64,
        body: String,
        fields: String,
    },
    /// Move the Gmail copy with this Message-ID to the Trash.
    Trash { message_id: String },
}

/// Work due at `now`: drafts changed since their last mirror, untouched for `quiet_secs`, and
/// old copies to trash; at most [`MAX_JOBS`], appends first.
pub fn due(conn: &Connection, now: i64, quiet_secs: i64) -> DbResult<Vec<Job>> {
    let mut jobs = Vec::new();
    let mut st = conn.prepare(
        "SELECT d.key, d.rev, d.body, d.fields FROM drafts d
         LEFT JOIN gmail_drafts g ON g.key = d.key
         WHERE d.rev != COALESCE(g.synced_rev, -1) AND d.saved_at <= ?1
           AND COALESCE(g.next_at, 0) <= ?2
           AND NOT EXISTS (SELECT 1 FROM imap_jobs j WHERE j.key = 'draft:' || d.key)
         ORDER BY d.saved_at LIMIT ?3",
    )?;
    let rows = st.query_map(params![now - quiet_secs, now, MAX_JOBS as i64], |r| {
        Ok(Job::Append {
            key: r.get(0)?,
            rev: r.get(1)?,
            body: r.get(2)?,
            fields: r.get(3)?,
        })
    })?;
    for r in rows {
        jobs.push(r?);
    }
    let left = MAX_JOBS - jobs.len();
    if left > 0 {
        let mut st =
            conn.prepare("SELECT message_id FROM gmail_drafts_trash WHERE next_at <= ?1 LIMIT ?2")?;
        let rows = st.query_map(params![now, left as i64], |r| {
            Ok(Job::Trash {
                message_id: r.get(0)?,
            })
        })?;
        for r in rows {
            jobs.push(r?);
        }
    }
    Ok(jobs)
}

/// True when any draft row exists.
pub fn any_draft(conn: &Connection) -> DbResult<bool> {
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM drafts)", [], |r| r.get(0))?)
}

/// Unix time the next job falls due (a draft's quiet period ending, a backoff ending), if any.
pub fn next_due_at(conn: &Connection, quiet_secs: i64) -> DbResult<Option<i64>> {
    let drafts: Option<i64> = conn
        .query_row(
            "SELECT MIN(MAX(d.saved_at + ?1, COALESCE(g.next_at, 0))) FROM drafts d
             LEFT JOIN gmail_drafts g ON g.key = d.key
             WHERE d.rev != COALESCE(g.synced_rev, -1)",
            [quiet_secs],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let trash: Option<i64> = conn
        .query_row("SELECT MIN(next_at) FROM gmail_drafts_trash", [], |r| {
            r.get(0)
        })
        .optional()?
        .flatten();
    Ok(match (drafts, trash) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    })
}

/// The APPEND of `key` at `rev` succeeded and Gmail's copy has `new_message_id`. A replaced
/// copy goes to the trash list. When the draft vanished meanwhile (sent, discarded) the new
/// copy goes straight there.
pub fn appended(conn: &Connection, key: &str, rev: i64, new_message_id: &str) -> DbResult<()> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM drafts WHERE key = ?1)",
        params![key],
        |r| r.get(0),
    )?;
    if !exists {
        conn.execute(
            "INSERT OR IGNORE INTO gmail_drafts_trash (message_id) VALUES (?1)",
            params![new_message_id],
        )?;
        return forget(conn, key);
    }
    let old: Option<String> = conn
        .query_row(
            "SELECT message_id FROM gmail_drafts WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if let Some(old) = old.filter(|o| o != new_message_id) {
        conn.execute(
            "INSERT OR IGNORE INTO gmail_drafts_trash (message_id) VALUES (?1)",
            params![old],
        )?;
    }
    conn.execute(
        "INSERT INTO gmail_drafts (key, message_id, synced_rev, tries, next_at, error)
         VALUES (?1, ?2, ?3, 0, 0, NULL)
         ON CONFLICT(key) DO UPDATE SET message_id = ?2, synced_rev = ?3,
             tries = 0, next_at = 0, error = NULL",
        params![key, new_message_id, rev],
    )?;
    Ok(())
}

/// The Gmail copy `message_id` is gone (trashed or not found).
pub fn trashed(conn: &Connection, message_id: &str) -> DbResult<()> {
    conn.execute(
        "DELETE FROM gmail_drafts_trash WHERE message_id = ?1",
        params![message_id],
    )?;
    Ok(())
}

/// Backoff after `tries` failures: 30 s * 4^(tries - 1) (30 s, 2 min, 8 min, 32 min); from
/// [`MAX_TRIES`] on the job is parked for a day.
fn backoff(tries: i64, now: i64) -> i64 {
    if tries >= MAX_TRIES {
        now + PARKED_SECS
    } else {
        now + 30 * 4_i64.pow((tries - 1).max(0) as u32)
    }
}

/// An APPEND of `key` was refused: back off, keep the error text.
pub fn failed_append(conn: &Connection, key: &str, now: i64, err: &str) -> DbResult<()> {
    let tries: i64 = conn
        .query_row(
            "SELECT tries FROM gmail_drafts WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    // A first-time row starts at synced_rev -1 so the draft stays due (rev 0 would match).
    conn.execute(
        "INSERT INTO gmail_drafts (key, message_id, synced_rev, tries, next_at, error)
         VALUES (?1, NULL, -1, ?2, ?3, ?4)
         ON CONFLICT(key) DO UPDATE SET tries = ?2, next_at = ?3, error = ?4",
        params![
            key,
            (tries + 1).min(MAX_TRIES),
            backoff(tries + 1, now),
            err
        ],
    )?;
    Ok(())
}

/// A trash of `message_id` failed: back off like [`failed_append`].
pub fn failed_trash(conn: &Connection, message_id: &str, now: i64) -> DbResult<()> {
    let tries: i64 = conn
        .query_row(
            "SELECT tries FROM gmail_drafts_trash WHERE message_id = ?1",
            params![message_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    conn.execute(
        "UPDATE gmail_drafts_trash SET tries = ?2, next_at = ?3 WHERE message_id = ?1",
        params![
            message_id,
            (tries + 1).min(MAX_TRIES),
            backoff(tries + 1, now)
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut c).unwrap();
        c
    }

    fn draft(c: &Connection, key: &str, rev: i64, saved_at: i64) {
        c.execute(
            "INSERT INTO drafts (key, body, fields, updated_at, rev, saved_at)
             VALUES (?1, 'hi', '{}', 1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET rev = ?2, saved_at = ?3",
            params![key, rev, saved_at],
        )
        .unwrap();
    }

    fn trash_ids(c: &Connection) -> Vec<String> {
        let mut st = c
            .prepare("SELECT message_id FROM gmail_drafts_trash ORDER BY 1")
            .unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    #[test]
    fn waits_for_the_quiet_period() {
        let c = db();
        draft(&c, "new", 1, 1000);
        assert!(due(&c, 1029, 30).unwrap().is_empty());
        assert_eq!(due(&c, 1030, 30).unwrap().len(), 1);
        assert_eq!(next_due_at(&c, 30).unwrap(), Some(1030));
    }

    #[test]
    fn append_then_changed_then_forgotten() {
        let c = db();
        draft(&c, "55", 1, 0);
        appended(&c, "55", 1, "<a@x>").unwrap();
        assert!(due(&c, 1000, 30).unwrap().is_empty());
        assert_eq!(next_due_at(&c, 30).unwrap(), None);
        draft(&c, "55", 2, 0);
        assert!(matches!(
            &due(&c, 1000, 30).unwrap()[..],
            [Job::Append { rev: 2, .. }]
        ));
        appended(&c, "55", 2, "<b@x>").unwrap();
        assert_eq!(trash_ids(&c), ["<a@x>"]);
        c.execute("DELETE FROM drafts WHERE key = '55'", [])
            .unwrap();
        forget(&c, "55").unwrap();
        assert_eq!(trash_ids(&c), ["<a@x>", "<b@x>"]);
        let jobs = due(&c, 1000, 30).unwrap();
        assert_eq!(jobs.len(), 2);
        trashed(&c, "<a@x>").unwrap();
        assert_eq!(trash_ids(&c), ["<b@x>"]);
    }

    #[test]
    fn forget_drops_the_queued_append_and_trashes_its_copy() {
        use crate::db::imap_jobs;
        let c = db();
        draft(&c, "new", 1, 0);
        let job = imap_jobs::Job::AppendDraft {
            key: "new".into(),
            rev: 1,
            message_id: "<old@x>".into(),
        };
        imap_jobs::put(&c, &job, Some(b"RAW"), 1).unwrap();
        c.execute("DELETE FROM drafts WHERE key = 'new'", [])
            .unwrap();
        forget(&c, "new").unwrap();
        assert_eq!(imap_jobs::count(&c).unwrap(), 0);
        assert_eq!(trash_ids(&c), ["<old@x>"]);
    }

    #[test]
    fn vanished_draft_trashes_the_new_copy() {
        let c = db();
        appended(&c, "gone", 3, "<n@x>").unwrap();
        assert_eq!(trash_ids(&c), ["<n@x>"]);
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM gmail_drafts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn failures_back_off_and_park() {
        let c = db();
        draft(&c, "new", 0, 0);
        failed_append(&c, "new", 100, "NO").unwrap();
        assert!(due(&c, 129, 30).unwrap().is_empty());
        assert_eq!(due(&c, 130, 30).unwrap().len(), 1);
        for _ in 0..6 {
            failed_append(&c, "new", 100, "NO").unwrap();
        }
        assert!(due(&c, 100 + 86_399, 30).unwrap().is_empty());
        assert_eq!(due(&c, 100 + 86_400, 30).unwrap().len(), 1);
        appended(&c, "new", 0, "<z@x>").unwrap();
        assert!(due(&c, 1_000_000, 30).unwrap().is_empty());

        c.execute(
            "INSERT INTO gmail_drafts_trash (message_id) VALUES ('<t@x>')",
            [],
        )
        .unwrap();
        failed_trash(&c, "<t@x>", 100).unwrap();
        assert!(due(&c, 129, 30).unwrap().is_empty());
        assert_eq!(due(&c, 130, 30).unwrap().len(), 1);
    }
}
