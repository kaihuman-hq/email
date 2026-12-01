//! One-time local repair `inbox_triage_v1` (migration 003).
//!
//! Before labels were normalized, Gmail's quoted `"\\Inbox"` was stored as `\\Inbox`,
//! so every backfilled thread landed in `done`. This rewrites stored labels in
//! decoded form and re-triages `done` threads that are still in Gmail's Inbox and
//! carry no `c/*` label. Local only: nothing is pushed to Gmail (no label is added
//! and `\Inbox` is never removed).

use rusqlite::{Connection, OptionalExtension, params};

use crate::config::Config;
use crate::db::threads;
use crate::db::{Container, DbResult};
use crate::imap::labels;
use crate::triage::rules::decide;

const NAME: &str = "inbox_triage_v1";

/// Run the repair if still pending. Returns the number of re-triaged threads.
pub fn repair_inbox_triage(conn: &mut Connection, cfg: &Config) -> DbResult<usize> {
    let tx = conn.transaction()?;
    let pending = tx
        .query_row(
            "SELECT 1 FROM pending_repairs WHERE name = ?1",
            [NAME],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !pending {
        return Ok(0);
    }
    normalize_stored_labels(&tx)?;
    let mut moved = 0;
    for gm_thrid in done_inbox_threads(&tx)? {
        let Some((from, own)) = latest_inbox_sender(&tx, gm_thrid, cfg)? else {
            continue;
        };
        let d = decide(&tx, &from, None, own, false)?;
        if d.container != Container::Done {
            threads::set_container(&tx, gm_thrid, d.container)?;
            moved += 1;
        }
        threads::refresh_thread(&tx, gm_thrid)?;
    }
    tx.execute("DELETE FROM pending_repairs WHERE name = ?1", [NAME])?;
    tx.commit()?;
    Ok(moved)
}

fn stored_labels(json: &str) -> Vec<String> {
    serde_json::from_str(json).unwrap_or_default()
}

fn normalize_stored_labels(conn: &Connection) -> DbResult<()> {
    let rows: Vec<(i64, String)> = conn
        .prepare("SELECT id, labels_json FROM messages")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, json) in rows {
        let fixed: Vec<String> = stored_labels(&json)
            .iter()
            .map(|l| labels::normalize(l))
            .collect();
        let fixed = serde_json::to_string(&fixed)?;
        if fixed != json {
            conn.execute(
                "UPDATE messages SET labels_json = ?2 WHERE id = ?1",
                params![id, fixed],
            )?;
        }
    }
    Ok(())
}

/// `done` threads with an `\Inbox` message and no `c/*` label on any message.
fn done_inbox_threads(conn: &Connection) -> DbResult<Vec<i64>> {
    let rows: Vec<(i64, String)> = conn
        .prepare(
            "SELECT m.gm_thrid, m.labels_json FROM messages m
             JOIN threads t ON t.gm_thrid = m.gm_thrid WHERE t.container = 'done'
             ORDER BY m.gm_thrid",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut out: Vec<i64> = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let thrid = rows[i].0;
        let (mut inbox, mut labeled) = (false, false);
        while i < rows.len() && rows[i].0 == thrid {
            for l in stored_labels(&rows[i].1) {
                inbox |= labels::is_inbox(&l);
                labeled |= Container::from_gmail_label(&l).is_some();
            }
            i += 1;
        }
        if inbox && !labeled {
            out.push(thrid);
        }
    }
    Ok(out)
}

/// Sender of the thread's newest message still in `\Inbox`, and whether it is own.
fn latest_inbox_sender(
    conn: &Connection,
    gm_thrid: i64,
    cfg: &Config,
) -> DbResult<Option<(String, bool)>> {
    let rows: Vec<(String, String)> = conn
        .prepare(
            "SELECT from_addr, labels_json FROM messages WHERE gm_thrid = ?1
             ORDER BY received_at DESC, id DESC",
        )?
        .query_map([gm_thrid], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(rows
        .into_iter()
        .find(|(_, l)| stored_labels(l).iter().any(|l| labels::is_inbox(l)))
        .map(|(from, _)| {
            let own = cfg.is_own_address(&from);
            (from, own)
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::db::rules::{RuleAction, upsert_rule};
    use crate::db::threads::{NewMessage, get_thread, thread_messages, upsert_message};

    fn msg(msgid: i64, thrid: i64, from: &str, labels: &[&str], read: bool) -> NewMessage {
        NewMessage {
            gm_msgid: msgid,
            gm_thrid: thrid,
            imap_uid: msgid as u32,
            message_id_header: format!("<{msgid}@t>"),
            in_reply_to: None,
            references_header: None,
            from_addr: from.into(),
            from_name: String::new(),
            to_addrs: vec![],
            cc_addrs: vec![],
            subject: "s".into(),
            body_text: "b".into(),
            body_html_clean: None,
            labels: labels.iter().map(|s| s.to_string()).collect(),
            is_read: read,
            headers: Default::default(),
            has_attachments: false,
            has_ics: false,
            received_at: 1000 + msgid,
        }
    }

    #[test]
    fn retriages_escaped_inbox_threads_once() {
        let db = Db::open_in_memory().unwrap();
        let cfg = Config::from_toml_str("[gmail]\nusername = \"me@gmail.com\"\n").unwrap();
        db.with_conn(|c| {
            upsert_rule(
                c,
                "boss@corp.com",
                RuleAction::Allow,
                Container::NeedsAnswer,
            )?;
            // Stored as the buggy sync wrote them: escaped system labels, all `done`.
            let bad = r"\\Inbox";
            upsert_message(c, &msg(1, 100, "x@new.com", &[], true), Container::Done)?;
            upsert_message(
                c,
                &msg(2, 100, "x@new.com", &[bad, r"\\Important"], false),
                Container::Done,
            )?;
            upsert_message(
                c,
                &msg(3, 200, "boss@corp.com", &[bad], false),
                Container::Done,
            )?;
            upsert_message(c, &msg(4, 300, "x@new.com", &[], false), Container::Done)?;
            upsert_message(
                c,
                &msg(5, 400, "x@new.com", &[bad, "c/feed"], true),
                Container::Done,
            )?;
            upsert_message(
                c,
                &msg(6, 500, "me@gmail.com", &[bad], true),
                Container::Done,
            )?;

            assert_eq!(repair_inbox_triage(c, &cfg)?, 2);
            let t = |id| get_thread(c, id).map(|t| t.unwrap());
            assert_eq!(
                (t(100)?.container, t(100)?.unread_count),
                ("screener".into(), 1)
            );
            assert_eq!(t(200)?.container, "needs-answer");
            assert_eq!(t(300)?.container, "done"); // archived
            assert_eq!(t(400)?.container, "done"); // has a c/* label: Gmail state wins
            assert_eq!(t(500)?.container, "done"); // own message
            assert_eq!(
                thread_messages(c, 100)?[1].labels,
                vec!["\\Inbox", "\\Important"]
            );

            // One-time: a thread the user archives later is not resurrected.
            threads::set_container(c, 100, Container::Done)?;
            assert_eq!(repair_inbox_triage(c, &cfg)?, 0);
            assert_eq!(get_thread(c, 100)?.unwrap().container, "done");
            Ok(())
        })
        .unwrap();
    }
}
