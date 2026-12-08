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
        "DELETE FROM outbox_attachments WHERE outbox_id IS NULL AND created_at < ?1",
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
        "SELECT filename, content_type, data FROM outbox_attachments
         WHERE outbox_id = ?1 ORDER BY pos, rowid",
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

/// Copy every file of an outbox row (uploads and forwarded copies, in order) into new
/// pending uploads, for "Edit and resend" of a failed send. Returns their metadata.
pub fn copy_to_pending(conn: &Connection, outbox_id: &str, now: i64) -> DbResult<Vec<Meta>> {
    let src: Vec<(String, String, i64, String)> = {
        let mut stmt = conn.prepare_cached(
            "SELECT id, filename, content_type, size FROM outbox_attachments
             WHERE outbox_id = ?1 ORDER BY pos, rowid",
        )?;
        let rows = stmt.query_map([outbox_id], |r| {
            Ok((r.get(1)?, r.get(2)?, r.get(3)?, r.get(0)?))
        })?;
        rows.collect::<Result<_, _>>()?
    };
    let mut out = Vec::with_capacity(src.len());
    for (filename, content_type, size, old) in src {
        let id = uuid::Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO outbox_attachments (id, filename, content_type, size, data, created_at)
             SELECT ?1, filename, content_type, size, data, ?2 FROM outbox_attachments
             WHERE id = ?3",
            params![id, now, old],
        )?;
        out.push(Meta {
            id,
            filename,
            content_type,
            size: size as u64,
        });
    }
    Ok(out)
}

/// Delete every file of an outbox row (sent, discarded after failing).
pub fn delete_for_outbox(conn: &Connection, outbox_id: &str) -> DbResult<usize> {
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
    fn copy_to_pending_keeps_the_original() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let a = insert_pending(c, "a.bin", "x/y", b"AAA", 100)?;
            let o = outbox::enqueue(c, "me@a.com", "{}", 0)?;
            attach(c, &o, std::slice::from_ref(&a.id))?;
            add_forwarded(c, &o, 1, &att("f.txt", b"F"), 100)?;
            let copies = copy_to_pending(c, &o, 200)?;
            let got: Vec<_> = copies.iter().map(|m| m.filename.as_str()).collect();
            assert_eq!(got, ["a.bin", "f.txt"]);
            assert_eq!(copies[0].size, 3);
            assert!(copies.iter().all(|m| m.id != a.id));
            let ids: Vec<String> = copies.iter().map(|m| m.id.clone()).collect();
            assert!(
                pending_meta(c, &ids)?.is_some(),
                "copies are pending uploads"
            );
            assert_eq!(load(c, &o)?.len(), 2, "the row keeps its files");
            assert_eq!(names(c, &o)?, ["a.bin", "f.txt"]);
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
