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
           AND d.origin != 'agent'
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

/// Nothing worth a Gmail copy: no text, no recipients, no subject, no files.
pub fn is_empty(body: &str, fields: &str) -> bool {
    let f: serde_json::Value = serde_json::from_str(fields).unwrap_or(serde_json::Value::Null);
    let blank = |k: &str| f[k].as_str().is_none_or(|v| v.trim().is_empty());
    body.trim().is_empty()
        && ["to", "cc", "bcc", "subject"].iter().all(|k| blank(k))
        && super::drafts::att_ids(&f).is_empty()
}

/// Emptied drafts (changed since their last mirror, quiet for `quiet_secs`) are not exported:
/// their Gmail copy, if any, goes to the trash list and the draft counts as mirrored at its
/// revision (a later edit exports it again). The drafts row stays.
pub fn retire_emptied(conn: &Connection, now: i64, quiet_secs: i64) -> DbResult<usize> {
    let rows: Vec<(String, i64, String, String)> = {
        let mut st = conn.prepare(
            "SELECT d.key, d.rev, d.body, d.fields FROM drafts d
             LEFT JOIN gmail_drafts g ON g.key = d.key
             WHERE d.rev != COALESCE(g.synced_rev, -1) AND d.saved_at <= ?1
               AND d.origin != 'agent'",
        )?;
        st.query_map([now - quiet_secs], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?
    };
    let mut n = 0;
    for (key, rev, body, fields) in rows {
        if !is_empty(&body, &fields) {
            continue;
        }
        conn.execute(
            "INSERT OR IGNORE INTO gmail_drafts_trash (message_id)
             SELECT message_id FROM gmail_drafts WHERE key = ?1 AND message_id IS NOT NULL",
            params![key],
        )?;
        conn.execute(
            "INSERT INTO gmail_drafts (key, message_id, synced_rev, tries, next_at, error)
             VALUES (?1, NULL, ?2, 0, 0, NULL)
             ON CONFLICT(key) DO UPDATE SET message_id = NULL, synced_rev = ?2,
                 tries = 0, next_at = 0, error = NULL, origin = 'ours', gm_msgid = NULL",
            params![key, rev],
        )?;
        n += 1;
    }
    Ok(n)
}

/// A draft written in Gmail was imported into `drafts` at `rev`: its Gmail copy is
/// `message_id` (X-GM-MSGID `gm_msgid`) and counts as mirrored, so it is not exported again
/// until edited here. A copy of ours it replaces goes to the trash list.
pub fn imported(
    conn: &Connection,
    key: &str,
    rev: i64,
    message_id: &str,
    gm_msgid: u64,
) -> DbResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO gmail_drafts_trash (message_id)
         SELECT message_id FROM gmail_drafts
         WHERE key = ?1 AND origin = 'ours' AND message_id IS NOT NULL AND message_id != ?2",
        params![key, message_id],
    )?;
    conn.execute(
        "INSERT INTO gmail_drafts
             (key, message_id, synced_rev, tries, next_at, error, origin, gm_msgid, appended_at)
         VALUES (?1, ?2, ?3, 0, 0, NULL, 'gmail', ?4, CAST(strftime('%s','now') AS INTEGER))
         ON CONFLICT(key) DO UPDATE SET message_id = ?2, synced_rev = ?3, tries = 0,
             next_at = 0, error = NULL, origin = 'gmail', gm_msgid = ?4,
             appended_at = excluded.appended_at",
        params![key, message_id, rev, gm_msgid as i64],
    )?;
    Ok(())
}

fn partial_key(message_id: &str) -> String {
    format!("draft_partial:{message_id}")
}

/// Mark (or unmark) the Gmail copy `message_id` as holding more than the imported draft (files
/// over the cap, a stubbed body): re-exporting the draft must not trash it.
pub fn set_partial(conn: &Connection, message_id: &str, partial: bool) -> DbResult<()> {
    if partial {
        conn.execute(
            "INSERT OR REPLACE INTO app_kv (key, value) VALUES (?1, '1')",
            params![partial_key(message_id)],
        )?;
    } else {
        conn.execute(
            "DELETE FROM app_kv WHERE key = ?1",
            params![partial_key(message_id)],
        )?;
    }
    Ok(())
}

fn is_partial(conn: &Connection, message_id: &str) -> DbResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM app_kv WHERE key = ?1)",
        params![partial_key(message_id)],
        |r| r.get(0),
    )?)
}

/// The imported Gmail draft with this Message-ID: `(key, gm_msgid of the imported copy)`.
pub fn imported_copy(conn: &Connection, message_id: &str) -> DbResult<Option<(String, i64)>> {
    Ok(conn
        .query_row(
            "SELECT key, COALESCE(gm_msgid, 0) FROM gmail_drafts
             WHERE origin = 'gmail' AND message_id = ?1",
            params![message_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// `rev` the Gmail copy of `key` holds (`None` = never mirrored).
pub fn synced_rev(conn: &Connection, key: &str) -> DbResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT synced_rev FROM gmail_drafts WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()?)
}

/// True when `message_id` is one this server generated: an exported copy, a copy waiting for
/// the trash, or a queued APPEND. Imported Gmail drafts are not ours.
pub fn is_ours(conn: &Connection, message_id: &str) -> DbResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM gmail_drafts WHERE message_id = ?1 AND origin = 'ours')
             OR EXISTS(SELECT 1 FROM gmail_drafts_trash WHERE message_id = ?1)
             OR EXISTS(SELECT 1 FROM imap_jobs WHERE key LIKE 'draft:%'
                       AND json_extract(job, '$.message_id') = ?1)",
        params![message_id],
        |r| r.get(0),
    )?)
}

/// Unix time the next job falls due (a draft's quiet period ending, a backoff ending), if any.
pub fn next_due_at(conn: &Connection, quiet_secs: i64) -> DbResult<Option<i64>> {
    let drafts: Option<i64> = conn
        .query_row(
            "SELECT MIN(MAX(d.saved_at + ?1, COALESCE(g.next_at, 0))) FROM drafts d
             LEFT JOIN gmail_drafts g ON g.key = d.key
             WHERE d.rev != COALESCE(g.synced_rev, -1) AND d.origin != 'agent'",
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
    // A partial import's Gmail original keeps its files / full text: it stays in Gmail.
    if let Some(old) = old.filter(|o| o != new_message_id)
        && !is_partial(conn, &old)?
    {
        conn.execute(
            "INSERT OR IGNORE INTO gmail_drafts_trash (message_id) VALUES (?1)",
            params![old],
        )?;
    }
    conn.execute(
        "INSERT INTO gmail_drafts (key, message_id, synced_rev, tries, next_at, error, appended_at)
         VALUES (?1, ?2, ?3, 0, 0, NULL, CAST(strftime('%s','now') AS INTEGER))
         ON CONFLICT(key) DO UPDATE SET message_id = ?2, synced_rev = ?3,
             tries = 0, next_at = 0, error = NULL, origin = 'ours', gm_msgid = NULL,
             appended_at = excluded.appended_at",
        params![key, new_message_id, rev],
    )?;
    Ok(())
}

/// What [`vanished`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Unchanged here since the mirror: the local draft (and its held uploads) was dropped.
    Dropped,
    /// Edited here since the mirror: kept, and exported again as a new copy.
    Reappend,
    /// The row no longer names that Message-ID (re-mirrored meanwhile): nothing done.
    Stale,
}

/// Seconds since a copy was written (APPEND or import) before it is checked: a copy written
/// moments ago may not be searchable yet, and must not read as gone.
pub const CHECK_MIN_AGE: i64 = 600;

/// Mirrored copies worth looking for in Gmail: `(key, message_id)`, at most `limit`. Copies on
/// the trash list, copies younger than [`CHECK_MIN_AGE`] and drafts with a queued job (an
/// APPEND may be in flight) are left out.
pub fn check_candidates(
    conn: &Connection,
    now: i64,
    limit: usize,
) -> DbResult<Vec<(String, String)>> {
    let mut st = conn.prepare(
        "SELECT g.key, g.message_id FROM gmail_drafts g
         WHERE g.message_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM gmail_drafts_trash t WHERE t.message_id = g.message_id)
           AND NOT EXISTS (SELECT 1 FROM imap_jobs j WHERE j.key = 'draft:' || g.key)
           AND g.appended_at <= ?2
         ORDER BY g.key LIMIT ?1",
    )?;
    let rows = st.query_map(params![limit as i64, now - CHECK_MIN_AGE], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The Gmail copy `message_id` of draft `key` is gone without our doing (sent or deleted in
/// Gmail). Unchanged here: drop the draft like a discard does, but queue no trash (nothing is
/// left to trash). Edited here: keep it and forget the copy, so the newer text is appended.
pub fn vanished(conn: &mut Connection, key: &str, message_id: &str) -> DbResult<Outcome> {
    let tx = conn.transaction()?;
    let row: Option<i64> = tx
        .query_row(
            "SELECT synced_rev FROM gmail_drafts WHERE key = ?1 AND message_id = ?2",
            params![key, message_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(synced) = row else {
        return Ok(Outcome::Stale);
    };
    let rev: Option<i64> = tx
        .query_row("SELECT rev FROM drafts WHERE key = ?1", params![key], |r| {
            r.get(0)
        })
        .optional()?;
    let out = if rev.is_some_and(|r| r != synced) {
        tx.execute(
            "UPDATE gmail_drafts SET message_id = NULL, synced_rev = -1, tries = 0, next_at = 0,
                 error = NULL, origin = 'ours', gm_msgid = NULL WHERE key = ?1",
            params![key],
        )?;
        Outcome::Reappend
    } else {
        tx.execute(
            "DELETE FROM outbox_attachments WHERE draft_key = ?1 AND outbox_id IS NULL",
            params![key],
        )?;
        tx.execute("DELETE FROM drafts WHERE key = ?1", params![key])?;
        tx.execute("DELETE FROM gmail_drafts WHERE key = ?1", params![key])?;
        Outcome::Dropped
    };
    tx.commit()?;
    Ok(out)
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
    fn emptied_draft_trashes_its_copy_and_is_not_exported() {
        let c = db();
        draft(&c, "7", 1, 0);
        appended(&c, "7", 1, "<a@x>").unwrap();
        c.execute(
            "UPDATE drafts SET body = '  ', rev = 2, saved_at = 100 WHERE key = '7'",
            [],
        )
        .unwrap();
        // Still inside the quiet period: nothing happens yet.
        assert_eq!(retire_emptied(&c, 120, 30).unwrap(), 0);
        assert_eq!(retire_emptied(&c, 130, 30).unwrap(), 1);
        assert_eq!(trash_ids(&c), ["<a@x>"]);
        assert_eq!(synced_rev(&c, "7").unwrap(), Some(2));
        assert!(
            due(&c, 1000, 30)
                .unwrap()
                .iter()
                .all(|j| !matches!(j, Job::Append { .. }))
        );
        // Typing again exports it.
        c.execute("UPDATE drafts SET body = 'hi', rev = 3 WHERE key = '7'", [])
            .unwrap();
        assert!(matches!(
            &due(&c, 1000, 30).unwrap()[..],
            [Job::Append { rev: 3, .. }, ..]
        ));
        assert!(is_empty(" \n", r#"{"to":" ","subject":""}"#));
        assert!(!is_empty("", r#"{"atts":"abc"}"#));
        assert!(!is_empty("", r#"{"subject":"s"}"#));
    }

    #[test]
    fn ours_by_mirror_row_trash_or_queued_append() {
        let c = db();
        draft(&c, "7", 1, 0);
        appended(&c, "7", 1, "<a@x>").unwrap();
        c.execute(
            "INSERT INTO gmail_drafts_trash (message_id) VALUES ('<t@x>')",
            [],
        )
        .unwrap();
        assert!(is_ours(&c, "<a@x>").unwrap() && is_ours(&c, "<t@x>").unwrap());
        assert!(!is_ours(&c, "<other@x>").unwrap());
        imported(&c, "8", 4, "<g@x>", 9).unwrap();
        assert!(!is_ours(&c, "<g@x>").unwrap());
        assert_eq!(imported_copy(&c, "<g@x>").unwrap(), Some(("8".into(), 9)));
        // Edited here and exported: the copy is ours again, the Gmail one goes to the trash.
        draft(&c, "8", 5, 0);
        appended(&c, "8", 5, "<n@x>").unwrap();
        assert!(is_ours(&c, "<n@x>").unwrap());
        assert!(trash_ids(&c).contains(&"<g@x>".to_string()));
        // An imported copy replacing one of ours trashes ours.
        imported(&c, "8", 6, "<g2@x>", 10).unwrap();
        assert!(trash_ids(&c).contains(&"<n@x>".to_string()));
        assert_eq!(synced_rev(&c, "8").unwrap(), Some(6));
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

    #[test]
    fn vanished_copies_drop_or_reappend() {
        use crate::db::imap_jobs;
        let mut c = db();
        draft(&c, "a", 2, 0);
        appended(&c, "a", 2, "<a@x>").unwrap();
        c.execute(
            "INSERT INTO outbox_attachments (id, filename, content_type, size, data, created_at, draft_key)
             VALUES ('u1', 'f', 'text/plain', 1, x'00', 1, 'a')",
            [],
        )
        .unwrap();
        assert_eq!(
            check_candidates(&c, crate::db::now_unix() + CHECK_MIN_AGE, 10).unwrap(),
            [("a".to_string(), "<a@x>".to_string())]
        );
        // A copy written moments ago is not checked yet (search may lag).
        assert!(
            check_candidates(&c, crate::db::now_unix(), 10)
                .unwrap()
                .is_empty()
        );
        // Stale message id: untouched.
        assert_eq!(vanished(&mut c, "a", "<old@x>").unwrap(), Outcome::Stale);
        assert!(synced_rev(&c, "a").unwrap().is_some());
        // Unchanged: dropped, uploads gone, nothing queued for the trash.
        assert_eq!(vanished(&mut c, "a", "<a@x>").unwrap(), Outcome::Dropped);
        fn n(c: &Connection, t: &str) -> i64 {
            c.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
                .unwrap()
        }
        assert_eq!(
            n(&c, "drafts") + n(&c, "gmail_drafts") + n(&c, "gmail_drafts_trash"),
            0
        );
        assert_eq!(n(&c, "outbox_attachments"), 0);

        // Edited since the mirror: kept and due again.
        draft(&c, "b", 1, 0);
        appended(&c, "b", 1, "<b@x>").unwrap();
        draft(&c, "b", 2, 0);
        assert_eq!(vanished(&mut c, "b", "<b@x>").unwrap(), Outcome::Reappend);
        assert_eq!(n(&c, "drafts"), 1);
        assert_eq!(n(&c, "gmail_drafts_trash"), 0);
        assert!(
            check_candidates(&c, crate::db::now_unix() + CHECK_MIN_AGE, 10)
                .unwrap()
                .is_empty()
        );
        assert!(matches!(
            &due(&c, 1000, 30).unwrap()[..],
            [Job::Append { rev: 2, .. }]
        ));

        // Not candidates: copy on the trash list, draft with a queued job.
        draft(&c, "c", 1, 0);
        appended(&c, "c", 1, "<c@x>").unwrap();
        draft(&c, "d", 1, 0);
        appended(&c, "d", 1, "<d@x>").unwrap();
        c.execute(
            "INSERT INTO gmail_drafts_trash (message_id) VALUES ('<c@x>')",
            [],
        )
        .unwrap();
        let job = imap_jobs::Job::AppendDraft {
            key: "d".into(),
            rev: 1,
            message_id: "<d2@x>".into(),
        };
        imap_jobs::put(&c, &job, Some(b"RAW"), 1).unwrap();
        assert!(
            check_candidates(&c, crate::db::now_unix() + CHECK_MIN_AGE, 10)
                .unwrap()
                .is_empty()
        );
    }
}
