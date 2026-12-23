//! Drafts on the server (v22 WP-C, migration 026). One row per compose slot; the browser keeps
//! its localStorage copy as the first write and syncs here.
//! fix WP-2 (migration 028): every accepted write bumps `rev`; a write names the `rev` it was
//! based on and loses (409 with the stored row) when another device wrote meanwhile. A write
//! without a base falls back to "an older `updated_at` loses". Uploads listed in a draft are held
//! (`outbox_attachments.draft_key`) and deleted with it.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::DbResult;

/// Max bytes of body + fields per draft.
pub const MAX_BYTES: usize = 256 * 1024;
/// Max owner rows (agent drafts have their own cap); the oldest (`updated_at`) are dropped beyond this.
pub const MAX_ROWS: i64 = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Draft {
    pub key: String,
    pub body: String,
    /// JSON object text (to, cc, bcc, subject, mode, ...).
    pub fields: String,
    pub updated_at: i64,
    /// Server revision (0 = never stored).
    pub rev: i64,
}

/// Outcome of a write.
#[derive(Debug, PartialEq, Eq)]
pub enum Put {
    /// Stored; the new revision.
    Saved(i64),
    /// The stored copy is newer; it is returned unchanged.
    Stale(Draft),
}

/// `new`, `<thrid>`, `resend:<id>`: ASCII letters, digits, `:`, `_`, `-`; 1 to 80 bytes.
pub fn valid_key(k: &str) -> bool {
    (1..=80).contains(&k.len())
        && k.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'))
}

pub fn get(conn: &Connection, key: &str) -> DbResult<Option<Draft>> {
    Ok(conn
        .query_row(
            "SELECT key, body, fields, updated_at, rev FROM drafts WHERE key = ?1",
            [key],
            |r| {
                Ok(Draft {
                    key: r.get(0)?,
                    body: r.get(1)?,
                    fields: r.get(2)?,
                    updated_at: r.get(3)?,
                    rev: r.get(4)?,
                })
            },
        )
        .optional()?)
}

/// Stores `d` unless another write came first: with `base` (the rev the writer started from) a
/// different stored rev loses; without it an older `updated_at` loses. `atts` = ids of pending
/// uploads the draft lists (held while the draft lives). Keeps at most [`MAX_ROWS`] rows.
pub fn put(
    conn: &mut Connection,
    d: &Draft,
    base: Option<i64>,
    atts: &[String],
    now: i64,
) -> DbResult<Put> {
    let tx = conn.transaction()?;
    let old = get(&tx, &d.key)?;
    if let Some(old) = old.as_ref() {
        let stale = match base {
            Some(b) => b != old.rev,
            None => old.updated_at > d.updated_at,
        };
        if stale {
            return Ok(Put::Stale(old.clone()));
        }
    }
    let rev = old.map_or(0, |o| o.rev) + 1;
    tx.execute(
        "INSERT INTO drafts (key, body, fields, updated_at, rev, saved_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(key) DO UPDATE SET body = ?2, fields = ?3, updated_at = ?4, rev = ?5,
           saved_at = ?6, origin = '', send_requested_at = NULL",
        params![d.key, d.body, d.fields, d.updated_at, rev, now],
    )?;
    // Uploads: the listed pending ones are held by this draft, the others it held are let go
    // (the 2-day purge takes them).
    tx.execute(
        "UPDATE outbox_attachments SET draft_key = NULL
         WHERE draft_key = ?1 AND outbox_id IS NULL",
        [&d.key],
    )?;
    for id in atts {
        tx.execute(
            "UPDATE outbox_attachments SET draft_key = ?1 WHERE id = ?2 AND outbox_id IS NULL",
            params![d.key, id],
        )?;
    }
    let dropped: Vec<String> = {
        let mut st = tx.prepare(
            "SELECT key FROM drafts WHERE origin <> 'agent'
                 ORDER BY updated_at DESC, key LIMIT -1 OFFSET ?1",
        )?;
        st.query_map([MAX_ROWS], |r| r.get(0))?
            .collect::<Result<_, _>>()?
    };
    for k in &dropped {
        remove(&tx, k)?;
    }
    tx.commit()?;
    Ok(Put::Saved(rev))
}

/// One line of the new-message draft list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Listed {
    pub key: String,
    pub subject: String,
    pub to: String,
    pub updated_at: i64,
    /// `local` (written here), `gmail` (imported from a draft written in Gmail), `agent`
    /// (written by an agent grant, not yet edited by the owner).
    pub origin: String,
    /// Name of the agent grant for `origin = "agent"`, else empty.
    pub client: String,
}

/// Non-empty drafts of new messages (keys `new` and `new:*`), newest first.
pub fn list_new(conn: &Connection) -> DbResult<Vec<Listed>> {
    let mut st = conn.prepare(
        "SELECT d.key, d.body, d.fields, d.updated_at, g.origin, d.origin = 'agent',
                COALESCE(a.name, 'an agent') FROM drafts d
         LEFT JOIN gmail_drafts g ON g.key = d.key
         LEFT JOIN agent_grants a ON a.id = d.grant_id
         WHERE d.key = 'new' OR d.key LIKE 'new:%' OR d.key LIKE 'agent:%' OR d.origin = 'agent'
         ORDER BY d.updated_at DESC, d.key",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, bool>(5)?,
            r.get::<_, String>(6)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (key, body, fields, updated_at, origin, agent, client) = row?;
        if super::gmail_drafts::is_empty(&body, &fields) {
            continue;
        }
        let f: serde_json::Value = serde_json::from_str(&fields).unwrap_or_default();
        let text = |k: &str| f[k].as_str().unwrap_or_default().to_string();
        out.push(Listed {
            key,
            subject: text("subject"),
            to: text("to"),
            updated_at,
            origin: if agent {
                "agent".into()
            } else if origin.as_deref() == Some("gmail") {
                "gmail".into()
            } else {
                "local".into()
            },
            client: if agent { client } else { String::new() },
        });
    }
    Ok(out)
}

/// Row, held pending uploads and the Gmail copy (to the trash list) of `key`.
fn remove(conn: &Connection, key: &str) -> DbResult<bool> {
    conn.execute(
        "DELETE FROM outbox_attachments WHERE draft_key = ?1 AND outbox_id IS NULL",
        [key],
    )?;
    super::gmail_drafts::forget(conn, key)?;
    Ok(conn.execute("DELETE FROM drafts WHERE key = ?1", [key])? > 0)
}

/// True when a row was removed. Pending uploads the draft held go with it; files already
/// attached to a queued mail stay there.
pub fn delete(conn: &mut Connection, key: &str) -> DbResult<bool> {
    let tx = conn.transaction()?;
    let gone = remove(&tx, key)?;
    tx.commit()?;
    Ok(gone)
}

/// Comma-separated upload ids in a draft's `fields.atts` (absent or not a string: none).
pub fn att_ids(fields: &serde_json::Value) -> Vec<String> {
    fields["atts"]
        .as_str()
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

/// Metadata of the uploads `ids` the draft `key` still holds, in that order (unknown, sent or
/// purged ones are left out).
pub fn files(
    conn: &Connection,
    key: &str,
    ids: &[String],
) -> DbResult<Vec<super::outbox_attachments::Meta>> {
    let mut out = Vec::new();
    for id in ids {
        let m = conn
            .query_row(
                "SELECT id, filename, content_type, size FROM outbox_attachments
                 WHERE id = ?1 AND draft_key = ?2 AND outbox_id IS NULL",
                params![id, key],
                |r| {
                    Ok(super::outbox_attachments::Meta {
                        id: r.get(0)?,
                        filename: r.get(1)?,
                        content_type: r.get(2)?,
                        size: r.get::<_, i64>(3)? as u64,
                    })
                },
            )
            .optional()?;
        out.extend(m);
    }
    Ok(out)
}

/// The data of `metas` (from [`files`]), in that order.
pub fn load_files(
    conn: &Connection,
    key: &str,
    metas: &[super::outbox_attachments::Meta],
) -> DbResult<Vec<crate::sender::Attachment>> {
    let mut out = Vec::new();
    for m in metas {
        let data: Option<Vec<u8>> = conn
            .query_row(
                "SELECT data FROM outbox_attachments
                 WHERE id = ?1 AND draft_key = ?2 AND outbox_id IS NULL",
                params![m.id, key],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(data) = data {
            out.push(crate::sender::Attachment {
                filename: m.filename.clone(),
                content_type: m.content_type.clone(),
                data,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut c).unwrap();
        c
    }
    fn d(key: &str, at: i64) -> Draft {
        Draft {
            key: key.into(),
            body: format!("b{at}"),
            fields: "{}".into(),
            updated_at: at,
            rev: 0,
        }
    }
    fn at_rev(mut x: Draft, rev: i64) -> Draft {
        x.rev = rev;
        x
    }

    #[test]
    fn older_write_loses() {
        let mut c = conn();
        let p = |c: &mut Connection, x: &Draft| put(c, x, None, &[], 1).unwrap();
        assert_eq!(p(&mut c, &d("new", 10)), Put::Saved(1));
        assert_eq!(p(&mut c, &d("new", 5)), Put::Stale(at_rev(d("new", 10), 1)));
        assert_eq!(p(&mut c, &d("new", 10)), Put::Saved(2));
        assert_eq!(get(&c, "new").unwrap(), Some(at_rev(d("new", 10), 2)));
    }

    #[test]
    fn keeps_newest_rows() {
        let mut c = conn();
        for i in 0..(MAX_ROWS + 3) {
            put(&mut c, &d(&format!("k{i}"), i), None, &[], 1).unwrap();
        }
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM drafts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, MAX_ROWS);
        assert!(get(&c, "k0").unwrap().is_none());
        assert!(get(&c, &format!("k{}", MAX_ROWS + 2)).unwrap().is_some());
    }

    #[test]
    fn rev_conflict_beats_clock() {
        let mut c = conn();
        assert_eq!(
            put(&mut c, &d("7", 10), Some(0), &[], 1).unwrap(),
            Put::Saved(1)
        );
        // Device B based on rev 1 writes; device A (also on rev 1, later clock) loses.
        assert_eq!(
            put(&mut c, &d("7", 5), Some(1), &[], 2).unwrap(),
            Put::Saved(2)
        );
        let got = put(&mut c, &d("7", 99), Some(1), &[], 3).unwrap();
        assert_eq!(got, Put::Stale(at_rev(d("7", 5), 2)));
        // "Keep mine": based on the rev it was shown.
        assert_eq!(
            put(&mut c, &d("7", 99), Some(2), &[], 4).unwrap(),
            Put::Saved(3)
        );
        // Gone elsewhere (sent): a write starts again.
        delete(&mut c, "7").unwrap();
        assert_eq!(
            put(&mut c, &d("7", 100), Some(3), &[], 5).unwrap(),
            Put::Saved(1)
        );
    }

    #[test]
    fn held_uploads_survive_purge_and_go_with_the_draft() {
        use crate::db::outbox_attachments as oa;
        let mut c = conn();
        let a = oa::insert_pending(&c, "a.txt", "text/plain", b"A", 100).unwrap();
        let b = oa::insert_pending(&c, "b.txt", "text/plain", b"B", 100).unwrap();
        let ids = vec![b.id.clone(), a.id.clone()];
        put(&mut c, &d("new", 1), Some(0), &ids, 100).unwrap();
        let f = files(&c, "new", &ids).unwrap();
        assert_eq!(
            f.iter().map(|m| m.filename.as_str()).collect::<Vec<_>>(),
            ["b.txt", "a.txt"]
        );
        // Days later another upload purges stale pending files, not held ones.
        oa::insert_pending(&c, "z", "x/y", b"Z", 100 + oa::PENDING_MAX_AGE_SECS + 1).unwrap();
        assert_eq!(files(&c, "new", &ids).unwrap().len(), 2);
        // Dropping one from the draft lets it go; discarding the draft deletes the rest.
        put(
            &mut c,
            &d("new", 2),
            Some(1),
            std::slice::from_ref(&a.id),
            101,
        )
        .unwrap();
        assert_eq!(files(&c, "new", &ids).unwrap().len(), 1);
        delete(&mut c, "new").unwrap();
        assert!(
            oa::pending_meta(&c, std::slice::from_ref(&a.id))
                .unwrap()
                .is_none()
        );
        assert!(
            oa::pending_meta(&c, std::slice::from_ref(&b.id))
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn att_ids_parse() {
        let v = serde_json::json!({"atts": " a, ,b"});
        assert_eq!(att_ids(&v), ["a", "b"]);
        assert!(att_ids(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn keys() {
        assert!(valid_key("new") && valid_key("123") && valid_key("resend:ab-1_2"));
        assert!(!valid_key("") && !valid_key("a/b") && !valid_key(&"x".repeat(81)));
    }
}
