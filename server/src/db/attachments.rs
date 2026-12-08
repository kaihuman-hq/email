//! Attachment metadata per message (`message_attachments`), filled at ingest.

use std::collections::HashMap;

use rusqlite::{Connection, params};

use super::DbResult;
use crate::imap::parse::AttachmentMeta;

/// One listed attachment. `idx` is the download index; `content_type` / `size` are `None`
/// for mail ingested before migration 020.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentRow {
    pub idx: usize,
    pub filename: String,
    pub content_type: Option<String>,
    pub size: Option<u64>,
}

/// Replace the stored attachments of a message; `list` is the downloadable list in order
/// (see `imap::parse::attachments`).
pub fn set(conn: &Connection, gm_msgid: i64, list: &[AttachmentMeta]) -> DbResult<()> {
    conn.execute(
        "DELETE FROM message_attachments WHERE gm_msgid = ?1",
        [gm_msgid],
    )?;
    let mut stmt = conn.prepare_cached(
        "INSERT INTO message_attachments (gm_msgid, filename, idx, content_type, size)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for (i, a) in list.iter().enumerate() {
        stmt.execute(params![
            gm_msgid,
            a.filename,
            i as i64,
            a.content_type,
            a.size as i64
        ])?;
    }
    Ok(())
}

/// Attachments of the given messages, in download order.
pub fn for_messages(conn: &Connection, ids: &[i64]) -> DbResult<HashMap<i64, Vec<AttachmentRow>>> {
    let mut out: HashMap<i64, Vec<AttachmentRow>> = HashMap::new();
    let mut stmt = conn.prepare_cached(
        "SELECT filename, idx, content_type, size FROM message_attachments
         WHERE gm_msgid = ?1 ORDER BY COALESCE(idx, 0), rowid",
    )?;
    for id in ids {
        let rows = stmt.query_map([id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })?;
        let mut list = Vec::new();
        for (pos, row) in rows.enumerate() {
            let (filename, idx, content_type, size) = row?;
            list.push(AttachmentRow {
                idx: idx.map_or(pos, |i| i as usize),
                filename,
                content_type,
                size: size.map(|n| n as u64),
            });
        }
        if !list.is_empty() {
            out.insert(*id, list);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn meta(name: &str, ct: &str, size: usize) -> AttachmentMeta {
        AttachmentMeta {
            filename: name.into(),
            content_type: ct.into(),
            size,
            ..Default::default()
        }
    }

    #[test]
    fn stores_index_type_size_and_allows_duplicate_names() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            set(
                c,
                7,
                &[
                    meta("a.pdf", "application/pdf", 10),
                    meta("a.pdf", "text/plain", 3),
                ],
            )?;
            let m = for_messages(c, &[7, 8])?;
            assert!(!m.contains_key(&8));
            let l = &m[&7];
            assert_eq!(l.len(), 2);
            assert_eq!((l[1].idx, l[1].size), (1, Some(3)));
            assert_eq!(l[0].content_type.as_deref(), Some("application/pdf"));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn old_rows_without_index_list_by_position() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            crate::db::search::set_attachment_names(c, 1, &["x.txt".into(), "y.txt".into()])?;
            let l = &for_messages(c, &[1])?[&1];
            assert_eq!((l[0].idx, l[1].idx), (0, 1));
            assert_eq!(l[1].size, None);
            Ok(())
        })
        .unwrap();
    }
}
