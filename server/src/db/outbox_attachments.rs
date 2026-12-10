//! Files attached to outgoing mail (`outbox_attachments`, migration 021; v17 WP-2).
//!
//! Lifecycle: upload -> pending (`outbox_id IS NULL`) -> [`attach`] to an outbox row ->
//! loaded by the worker -> deleted when the row is `sent` or a `failed` row is discarded. Undo releases uploaded
//! files back to pending (a restored compose can send them again) and drops forward copies.

use rusqlite::{Connection, OptionalExtension, params};

use super::DbResult;
use crate::sender::Attachment;

/// Pending uploads older than this are purged on each upload.
pub const PENDING_MAX_AGE_SECS: i64 = 2 * 86_400;

/// Metadata of one stored file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    pub id: String,
    pub filename: String,
    pub content_type: String,
    pub size: u64,
}

/// Store an upload as pending; also purges stale pending uploads. Returns its id.
pub fn insert_pending(
    conn: &Connection,
    filename: &str,
    content_type: &str,
    data: &[u8],
    now: i64,
) -> DbResult<Meta> {
    conn.execute(
        "DELETE FROM outbox_attachments WHERE outbox_id IS NULL AND created_at < ?1
           AND (draft_key IS NULL OR draft_key NOT IN (SELECT key FROM drafts))",
        [now - PENDING_MAX_AGE_SECS],
    )?;
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO outbox_attachments (id, filename, content_type, size, data, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, filename, content_type, data.len() as i64, data, now],
    )?;
    Ok(Meta {
        id,
        filename: filename.into(),
        content_type: content_type.into(),
        size: data.len() as u64,
    })
}

/// Remove a pending upload (never one that belongs to an outbox row).
pub fn delete_pending(conn: &Connection, id: &str) -> DbResult<bool> {
    Ok(conn.execute(
        "DELETE FROM outbox_attachments WHERE id = ?1 AND outbox_id IS NULL",
        [id],
    )? > 0)
}

/// Metadata of the pending uploads `ids`, in that order; `None` when any is unknown, not
/// pending, or listed twice.
pub fn pending_meta(conn: &Connection, ids: &[String]) -> DbResult<Option<Vec<Meta>>> {
    let mut out: Vec<Meta> = Vec::new();
    for id in ids {
        if out.iter().any(|m| &m.id == id) {
            return Ok(None);
        }
        let m = conn
            .query_row(
                "SELECT id, filename, content_type, size FROM outbox_attachments
                 WHERE id = ?1 AND outbox_id IS NULL",
                [id],
                |r| {
                    Ok(Meta {
                        id: r.get(0)?,
                        filename: r.get(1)?,
                        content_type: r.get(2)?,
                        size: r.get::<_, i64>(3)? as u64,
                    })
                },
            )
            .optional()?;
        match m {
            Some(m) => out.push(m),
            None => return Ok(None),
        }
    }
    Ok(Some(out))
}

/// Attach the pending uploads `ids` to an outbox row, keeping their order (`pos` 0..).
/// Call before the forwarded copies are added (they come after).
pub fn attach(conn: &Connection, outbox_id: &str, ids: &[String]) -> DbResult<()> {
    for (pos, id) in ids.iter().enumerate() {
        conn.execute(
            "UPDATE outbox_attachments SET outbox_id = ?2, pos = ?3
             WHERE id = ?1 AND outbox_id IS NULL",
            params![id, outbox_id, pos as i64],
        )?;
    }
    Ok(())
}

/// "Send separately": give row `to` a `fwd = 1` copy of every file of row `from`. The copy
/// shares the bytes (`blob_of`), so no file data is written again (an undo drops the copies;
/// only the originals go back to pending).
pub fn copy_files(conn: &Connection, from: &str, to: &str, now: i64) -> DbResult<usize> {
    let ids: Vec<String> = list(conn, from)?.into_iter().map(|m| m.id).collect();
    for id in &ids {
        conn.execute(
            "INSERT INTO outbox_attachments
                (id, outbox_id, pos, filename, content_type, size, data, fwd, created_at, blob_of)
             SELECT ?2, ?3, pos, filename, content_type, size, x'', 1, ?4, COALESCE(blob_of, id)
             FROM outbox_attachments WHERE id = ?1",
            params![id, uuid::Uuid::new_v4().to_string(), to, now],
        )?;
    }
    Ok(ids.len())
}

/// Before rows that hold shared bytes are deleted: hand the bytes of each holder among
/// `ids` to one dependent copy and repoint the others (a one-off copy, off the send path).
fn promote_holders(conn: &Connection, where_sql: &str, arg: &str) -> DbResult<()> {
    let holders: Vec<String> = {
        let mut st = conn.prepare(&format!(
            "SELECT id FROM outbox_attachments h WHERE ({where_sql})
               AND EXISTS (SELECT 1 FROM outbox_attachments d WHERE d.blob_of = h.id)"
        ))?;
        st.query_map([arg], |r| r.get(0))?
            .collect::<Result<_, _>>()?
    };
    for h in holders {
        let heir: Option<String> = conn
            .query_row(
                "SELECT id FROM outbox_attachments WHERE blob_of = ?1
                   AND NOT (outbox_id IS (SELECT outbox_id FROM outbox_attachments WHERE id = ?1))
                 ORDER BY rowid LIMIT 1",
                [&h],
                |r| r.get(0),
            )
            .optional()?;
        let Some(heir) = heir else { continue };
        conn.execute(
            "UPDATE outbox_attachments SET data = (SELECT data FROM outbox_attachments WHERE id = ?1),
               blob_of = NULL WHERE id = ?2",
            params![h, heir],
        )?;
        conn.execute(
            "UPDATE outbox_attachments SET blob_of = ?2 WHERE blob_of = ?1",
            params![h, heir],
        )?;
    }
    Ok(())
}

/// Store a copy of a forwarded original's attachment on an outbox row, after the uploads.
pub fn add_forwarded(
    conn: &Connection,
    outbox_id: &str,
    pos: usize,
    a: &Attachment,
    now: i64,
) -> DbResult<()> {
    conn.execute(
        "INSERT INTO outbox_attachments
            (id, outbox_id, pos, filename, content_type, size, data, fwd, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8)",
        params![
            uuid::Uuid::new_v4().to_string(),
            outbox_id,
            pos as i64,
            a.filename,
            a.content_type,
            a.data.len() as i64,
            a.data,
            now
        ],
    )?;
    Ok(())
}

/// The files of an outbox row, in order, ready for `OutgoingEmail::attachments`.
pub fn load(conn: &Connection, outbox_id: &str) -> DbResult<Vec<Attachment>> {
    let mut stmt = conn.prepare_cached(
        "SELECT a.filename, a.content_type,
                CASE WHEN a.blob_of IS NULL THEN a.data
                     ELSE (SELECT b.data FROM outbox_attachments b WHERE b.id = a.blob_of) END
         FROM outbox_attachments a WHERE a.outbox_id = ?1 ORDER BY a.pos, a.rowid",
    )?;
    let rows = stmt.query_map([outbox_id], |r| {
        Ok(Attachment {
            filename: r.get(0)?,
            content_type: r.get(1)?,
            data: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Undo: uploaded files go back to pending, forwarded copies are dropped.
pub fn release(conn: &Connection, outbox_id: &str) -> DbResult<()> {
    conn.execute(
        "DELETE FROM outbox_attachments WHERE outbox_id = ?1 AND fwd = 1",
        [outbox_id],
    )?;
    conn.execute(
        "UPDATE outbox_attachments SET outbox_id = NULL WHERE outbox_id = ?1",
        [outbox_id],
    )?;
    Ok(())
}

/// File names of an outbox row, in order (no data read).
pub fn names(conn: &Connection, outbox_id: &str) -> DbResult<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT filename FROM outbox_attachments WHERE outbox_id = ?1 ORDER BY pos, rowid",
    )?;
    let rows = stmt.query_map([outbox_id], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Metadata of an outbox row's files (uploads and forwarded), in send order.
pub fn list(conn: &Connection, outbox_id: &str) -> DbResult<Vec<Meta>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, filename, content_type, size FROM outbox_attachments
         WHERE outbox_id = ?1 ORDER BY pos, rowid",
    )?;
    let rows = stmt.query_map([outbox_id], |r| {
        Ok(Meta {
            id: r.get(0)?,
            filename: r.get(1)?,
            content_type: r.get(2)?,
            size: r.get::<_, i64>(3)? as u64,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Move every file of outbox row `from` onto row `to`, positions from `start` on ("Edit and
/// resend": the failed row is deleted in the same transaction). Returns the number moved.
pub fn move_files(conn: &Connection, from: &str, to: &str, start: usize) -> DbResult<usize> {
    let ids: Vec<String> = list(conn, from)?.into_iter().map(|m| m.id).collect();
    for (i, id) in ids.iter().enumerate() {
        conn.execute(
            "UPDATE outbox_attachments SET outbox_id = ?2, pos = ?3 WHERE id = ?1",
            params![id, to, (start + i) as i64],
        )?;
    }
    Ok(ids.len())
}

/// Delete every file of an outbox row (sent, discarded after failing).
pub fn delete_for_outbox(conn: &Connection, outbox_id: &str) -> DbResult<usize> {
    promote_holders(conn, "h.outbox_id = ?1", outbox_id)?;
    Ok(conn.execute(
        "DELETE FROM outbox_attachments WHERE outbox_id = ?1",
        [outbox_id],
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Db, outbox};

    fn att(name: &str, data: &[u8]) -> Attachment {
        Attachment {
            filename: name.into(),
            content_type: "application/octet-stream".into(),
            data: data.to_vec(),
        }
    }

    #[test]
    fn upload_attach_load_in_order() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let a = insert_pending(c, "a.bin", "image/png", b"AAA", 100)?;
            let b = insert_pending(c, "b.bin", "text/plain", b"BB", 100)?;
            let ids = vec![b.id.clone(), a.id.clone()];
            let metas = pending_meta(c, &ids)?.unwrap();
            assert_eq!((metas[0].size, metas[1].size), (2, 3));
            assert!(pending_meta(c, &["nope".into()])?.is_none());
            assert!(pending_meta(c, &[a.id.clone(), a.id.clone()])?.is_none());
            let o = outbox::enqueue(c, "me@a.com", "{}", 0)?;
            attach(c, &o, &ids)?;
            add_forwarded(c, &o, 2, &att("fwd.txt", b"F"), 100)?;
            let l = load(c, &o)?;
            let names: Vec<_> = l.iter().map(|x| x.filename.as_str()).collect();
            assert_eq!(names, ["b.bin", "a.bin", "fwd.txt"]);
            assert_eq!(l[1].data, b"AAA");
            // Attached files are no longer pending and cannot be deleted by id.
            assert!(pending_meta(c, std::slice::from_ref(&a.id))?.is_none());
            assert!(!delete_pending(c, &a.id)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn release_keeps_uploads_and_drops_forwarded() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let a = insert_pending(c, "a.bin", "x/y", b"AAA", 100)?;
            let o = outbox::enqueue(c, "me@a.com", "{}", 0)?;
            attach(c, &o, std::slice::from_ref(&a.id))?;
            add_forwarded(c, &o, 1, &att("f", b"F"), 100)?;
            release(c, &o)?;
            assert!(load(c, &o)?.is_empty());
            assert!(pending_meta(c, std::slice::from_ref(&a.id))?.is_some());
            assert!(delete_pending(c, &a.id)?);
            assert!(!delete_pending(c, &a.id)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn move_files_moves_every_file_in_order() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let a = insert_pending(c, "a.bin", "x/y", b"AAA", 100)?;
            let o = outbox::enqueue(c, "me@a.com", "{}", 0)?;
            attach(c, &o, std::slice::from_ref(&a.id))?;
            add_forwarded(c, &o, 1, &att("f.txt", b"F"), 100)?;
            let got: Vec<_> = list(c, &o)?.into_iter().map(|m| m.filename).collect();
            assert_eq!(got, ["a.bin", "f.txt"]);
            let n = outbox::enqueue(c, "me@a.com", "{}", 0)?;
            let b = insert_pending(c, "b.bin", "x/y", b"B", 100)?;
            attach(c, &n, std::slice::from_ref(&b.id))?;
            assert_eq!(move_files(c, &o, &n, 1)?, 2);
            assert!(list(c, &o)?.is_empty());
            assert_eq!(names(c, &n)?, ["b.bin", "a.bin", "f.txt"]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn stale_pending_uploads_are_purged_on_upload() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let old = insert_pending(c, "old", "x/y", b"1", 100)?;
            let o = outbox::enqueue(c, "me@a.com", "{}", 0)?;
            let kept = insert_pending(c, "kept", "x/y", b"2", 100)?;
            attach(c, &o, std::slice::from_ref(&kept.id))?;
            insert_pending(c, "new", "x/y", b"3", 100 + PENDING_MAX_AGE_SECS + 1)?;
            assert!(pending_meta(c, &[old.id])?.is_none());
            assert_eq!(load(c, &o)?.len(), 1, "queued files survive the purge");
            assert_eq!(delete_for_outbox(c, &o)?, 1);
            Ok(())
        })
        .unwrap();
    }
}
