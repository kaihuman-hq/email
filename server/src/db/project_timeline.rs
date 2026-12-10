//! Sent timeline of a project (docs/workflow-api.md, "Projects", "Sent timeline"): my sent
//! messages of the project's live threads, newest first; runs of received mail between them
//! fold into one count mark.

use rusqlite::Connection;

use super::DbResult;
use super::contacts::parse_addr;

/// Messages read per timeline (newest first); older mail is not shown.
pub const READ_MAX: i64 = 400;
/// Sent entries kept (the rest is dropped, the count stays exact up to `READ_MAX`).
pub const SENT_MAX: usize = 60;

/// One message as read for the timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlMsg {
    pub gm_thrid: i64,
    pub at: i64,
    pub from: String,
    /// `To` entries as stored (`Name <a@b>` or `a@b`).
    pub to: Vec<String>,
    pub subject: String,
}

/// A timeline line: a sent mail, or a run of `n` received mails (newest of them `at`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Sent {
        gm_thrid: i64,
        at: i64,
        /// First recipient's name, else address.
        to: String,
        /// Other To recipients.
        more: usize,
        subject: String,
    },
    Received {
        gm_thrid: i64,
        at: i64,
        n: usize,
    },
}

/// Messages of `label`'s live threads, newest first, at most `READ_MAX`.
/// Plan: `idx_thread_labels_cover` (label) -> threads (pk) -> `idx_messages_thread`.
pub fn read(conn: &Connection, label: &str) -> DbResult<Vec<TlMsg>> {
    let mut st = conn.prepare_cached(
        "SELECT m.gm_thrid, m.received_at, m.from_addr, m.to_addrs, m.subject
         FROM thread_labels tl
         JOIN threads t ON t.gm_thrid = tl.gm_thrid
         JOIN messages m ON m.gm_thrid = tl.gm_thrid
         WHERE tl.label = ?1 AND t.trashed_at IS NULL
         ORDER BY m.received_at DESC, m.id DESC LIMIT ?2",
    )?;
    let rows = st.query_map(rusqlite::params![label, READ_MAX], |r| {
        let to: String = r.get(3)?;
        Ok(TlMsg {
            gm_thrid: r.get(0)?,
            at: r.get(1)?,
            from: r.get(2)?,
            to: serde_json::from_str(&to).unwrap_or_default(),
            subject: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Fold newest-first messages into entries (pure). Empty when nothing was sent by `me`.
/// Received mail older than the oldest kept sent entry is dropped.
pub fn build(msgs: &[TlMsg], me: &[String]) -> Vec<Entry> {
    let mine = |a: &str| me.iter().any(|m| m.eq_ignore_ascii_case(a.trim()));
    let mut out: Vec<Entry> = Vec::new();
    let (mut sent, mut cut) = (0, false);
    for m in msgs {
        if mine(&m.from) {
            if sent == SENT_MAX {
                cut = true;
                break;
            }
            sent += 1;
            let first = m.to.iter().find_map(|a| parse_addr(a));
            let to = first.map_or_else(String::new, |(n, a)| if n.is_empty() { a } else { n });
            out.push(Entry::Sent {
                gm_thrid: m.gm_thrid,
                at: m.at,
                to,
                more: m.to.len().saturating_sub(1),
                subject: m.subject.clone(),
            });
        } else if let Some(Entry::Received { n, .. }) = out.last_mut() {
            *n += 1;
        } else {
            out.push(Entry::Received {
                gm_thrid: m.gm_thrid,
                at: m.at,
                n: 1,
            });
        }
    }
    if cut && matches!(out.last(), Some(Entry::Received { .. })) {
        // Mail between the last kept and the first dropped sent message.
        out.pop();
    }
    if sent == 0 { Vec::new() } else { out }
}

/// Number of sent entries.
pub fn sent_count(e: &[Entry]) -> usize {
    e.iter().filter(|e| matches!(e, Entry::Sent { .. })).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(t: i64, at: i64, from: &str, to: &[&str]) -> TlMsg {
        TlMsg {
            gm_thrid: t,
            at,
            from: from.into(),
            to: to.iter().map(|s| s.to_string()).collect(),
            subject: format!("s{t}"),
        }
    }

    #[test]
    fn folds_received_runs_and_names_the_first_recipient() {
        let me = vec!["me@a.com".to_string()];
        let msgs = [
            m(1, 9, "x@y", &[]),
            m(1, 8, "x@y", &[]),
            m(2, 7, "ME@a.com", &["\"Ann\" <ann@x>", "b@x"]),
            m(2, 6, "x@y", &[]),
            m(3, 5, "me@a.com", &["bob@x"]),
        ];
        assert_eq!(
            build(&msgs, &me),
            vec![
                Entry::Received {
                    gm_thrid: 1,
                    at: 9,
                    n: 2
                },
                Entry::Sent {
                    gm_thrid: 2,
                    at: 7,
                    to: "Ann".into(),
                    more: 1,
                    subject: "s2".into()
                },
                Entry::Received {
                    gm_thrid: 2,
                    at: 6,
                    n: 1
                },
                Entry::Sent {
                    gm_thrid: 3,
                    at: 5,
                    to: "bob@x".into(),
                    more: 0,
                    subject: "s3".into()
                },
            ]
        );
    }

    #[test]
    fn nothing_sent_means_no_timeline_and_cap_holds() {
        let me = vec!["me@a.com".to_string()];
        assert!(build(&[m(1, 1, "x@y", &[])], &me).is_empty());
        let many: Vec<_> = (0..SENT_MAX as i64 + 5)
            .flat_map(|i| {
                [
                    m(i, 100 - i, "me@a.com", &["a@b"]),
                    m(i, 99 - i, "x@y", &[]),
                ]
            })
            .collect();
        let e = build(&many, &me);
        assert_eq!(sent_count(&e), SENT_MAX);
        assert!(matches!(e.last(), Some(Entry::Sent { .. })));
    }
}
