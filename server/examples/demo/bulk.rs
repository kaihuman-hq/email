//! `DEMO_BULK=<n>` (v22 merge): n more threads in each overview quadrant (Needs answer, Waiting,
//! Feed, Records), one distinct sender each so nothing stacks; threads 20000+. Fills the quads past
//! the 12-item cap so `web/e2e/v22-measure.mjs` measures it.

use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix};
use email_server::web::overview::QUADS;

pub fn seed(db: &Db) -> anyhow::Result<()> {
    let n: i64 = std::env::var("DEMO_BULK")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
        .clamp(0, 500);
    if n == 0 {
        return Ok(());
    }
    db.with_conn(|c| {
        for (q, container) in QUADS.iter().enumerate() {
            for i in 0..n {
                let id = 20_000 + q as i64 * 1_000 + i;
                put(c, id, *container, i)?;
            }
        }
        Ok(())
    })?;
    Ok(())
}

fn put(
    c: &mut rusqlite::Connection,
    id: i64,
    container: Container,
    i: i64,
) -> email_server::db::DbResult<()> {
    upsert_message(
        c,
        &NewMessage {
            gm_msgid: id + 100_000,
            gm_thrid: id,
            imap_uid: (id + 100_000) as u32,
            message_id_header: format!("<b{id}@demo.example>"),
            from_addr: format!("person{id}@bulk.example"),
            from_name: format!("Person {id}"),
            to_addrs: vec!["Sam Example <me@example.com>".into()],
            subject: format!("Bulk thread {i} about the quarterly plan"),
            body_text: "Filler text for the overview measurement.".into(),
            is_read: i % 3 != 0,
            received_at: now_unix() - 86_400 * 3 - i * 600,
            ..Default::default()
        },
        container,
    )?;
    Ok(())
}
