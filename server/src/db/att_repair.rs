//! One-time repair of mail ingested before named inline parts (Apple Mail PDFs) counted as
//! attachments: candidates = Gmail `has:attachment` hits stored without attachments; the sync
//! worker refetches them in small batches and stores the new parse (`app_kv` `att_repair_v1`).

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::DbResult;
use crate::imap::parse::{self, ParsedMessage};

pub const KEY: &str = "att_repair_v1";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub done: bool,
    /// `None` until the Gmail search ran; then the UIDs still to refetch.
    pub pending: Option<Vec<u32>>,
}

pub fn read(conn: &Connection) -> DbResult<State> {
    let v: Option<String> = conn
        .query_row("SELECT value FROM app_kv WHERE key = ?1", [KEY], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(v.and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default())
}

fn write(conn: &Connection, s: &State) -> DbResult<()> {
    conn.execute(
        "INSERT INTO app_kv (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![KEY, serde_json::to_string(s)?],
    )?;
    Ok(())
}

/// Keep the search hits that are stored without attachments.
pub fn set_candidates(conn: &Connection, hits: &[u32]) -> DbResult<usize> {
    let mut stmt = conn.prepare_cached(
        "SELECT 1 FROM messages WHERE imap_uid = ?1 AND has_attachments = 0 LIMIT 1",
    )?;
    let mut pending = Vec::new();
    for uid in hits {
        if stmt.exists([uid])? {
            pending.push(*uid);
        }
    }
    let n = pending.len();
    write(
        conn,
        &State {
            done: n == 0,
            pending: Some(pending),
        },
    )?;
    Ok(n)
}

/// Stop the repair (search refused or nothing left).
pub fn finish(conn: &Connection) -> DbResult<()> {
    write(
        conn,
        &State {
            done: true,
            pending: Some(Vec::new()),
        },
    )
}

/// Next UIDs to refetch (front of the list).
pub fn next_batch(conn: &Connection, n: usize) -> DbResult<Vec<u32>> {
    let s = read(conn)?;
    Ok(s.pending.unwrap_or_default().into_iter().take(n).collect())
}

/// Store the new parse of one refetched message: attachments, flag and the full body. Only
/// upgrades: a parse without attachments (e.g. a stub for oversized mail) changes nothing.
pub fn apply(conn: &Connection, gm_msgid: i64, p: &ParsedMessage) -> DbResult<bool> {
    let list: Vec<_> = p
        .attachments
        .iter()
        .filter(|a| parse::is_downloadable(a))
        .cloned()
        .collect();
    if list.is_empty() {
        return Ok(false);
    }
    let n = conn.execute(
        "UPDATE messages SET has_attachments = 1, body_text = ?2, body_html_clean = ?3
         WHERE gm_msgid = ?1",
        params![gm_msgid, p.body_text, p.body_html_clean],
    )?;
    if n > 0 {
        super::attachments::set(conn, gm_msgid, &list)?;
    }
    Ok(n > 0)
}

/// Drop handled UIDs; the repair is done when none are left.
pub fn handled(conn: &Connection, uids: &[u32]) -> DbResult<()> {
    let mut s = read(conn)?;
    let left: Vec<u32> = s
        .pending
        .unwrap_or_default()
        .into_iter()
        .filter(|u| !uids.contains(u))
        .collect();
    s.done = left.is_empty();
    s.pending = Some(left);
    write(conn, &s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::db::threads::{Container, NewMessage, upsert_message};

    fn msg(c: &mut Connection, id: i64, att: bool) {
        let m = NewMessage {
            gm_msgid: id,
            gm_thrid: id,
            imap_uid: id as u32,
            message_id_header: format!("<{id}@t>"),
            from_addr: "me@x.example".into(),
            subject: "s".into(),
            received_at: id,
            has_attachments: att,
            ..Default::default()
        };
        upsert_message(c, &m, Container::Done).unwrap();
    }

    #[test]
    fn repairs_hits_stored_without_attachments() {
        Db::open_in_memory()
            .unwrap()
            .with_conn(|c| {
                assert_eq!(read(c)?, State::default());
                msg(c, 1, false);
                msg(c, 2, true);
                assert_eq!(set_candidates(c, &[1, 2, 99])?, 1);
                assert_eq!(next_batch(c, 10)?, [1]);
                let raw = crate::imap::parse::tests::APPLE_INLINE_PDF;
                let p = crate::imap::parse::parse(raw).unwrap();
                assert!(apply(c, 1, &p)?);
                let names: Vec<String> = crate::db::attachments::for_messages(c, &[1])?[&1]
                    .iter()
                    .map(|a| a.filename.clone())
                    .collect();
                assert_eq!(names, ["Rechnung.pdf", "photo.jpg"]);
                let (att, body): (bool, String) = c.query_row(
                    "SELECT has_attachments, body_html_clean FROM messages WHERE gm_msgid = 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                assert!(att && body.contains("Gruss"));
                // A parse without attachments (oversized stub) changes nothing.
                assert!(!apply(c, 2, &ParsedMessage::default())?);
                handled(c, &[1])?;
                assert!(read(c)?.done);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn no_hits_means_done() {
        Db::open_in_memory()
            .unwrap()
            .with_conn(|c| {
                set_candidates(c, &[])?;
                assert!(read(c)?.done);
                Ok(())
            })
            .unwrap();
    }
}
