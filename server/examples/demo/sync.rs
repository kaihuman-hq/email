//! `DEMO_SYNC_PROBLEM=1`: one parked `imap_queue` row (a label change Gmail refused five times),
//! so `/sync/problems` (v20 WP-B) has something to show. Off by default.

use email_server::db::{Db, imap_queue, now_unix};

pub fn seed(db: &Db) -> anyhow::Result<()> {
    if !std::env::var("DEMO_SYNC_PROBLEM").is_ok_and(|v| v == "1") {
        return Ok(());
    }
    db.with_conn(|c| {
        let (t, uid): (i64, i64) = c.query_row(
            "SELECT t.gm_thrid, m.imap_uid FROM threads t JOIN messages m ON m.gm_thrid = t.gm_thrid
             WHERE t.container = 'needs-answer' ORDER BY t.last_message_at DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let op = imap_queue::Op::Labels {
            uids: vec![uid as u32],
            add: vec!["c/waiting".into(), "Clients/2027".into()],
            remove: vec!["c/needs-answer".into()],
        };
        let now = now_unix();
        let id = imap_queue::push(c, Some(t), &op, now - 3 * 3_600)?;
        for _ in 0..imap_queue::MAX_TRIES {
            imap_queue::failed(
                c,
                &[id],
                "NO [CANNOT] Invalid label name: Clients/2027 (Failure)",
                now - 600,
            )?;
        }
        Ok(())
    })?;
    Ok(())
}
