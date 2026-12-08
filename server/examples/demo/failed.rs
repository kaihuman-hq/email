//! `DEMO_SEND_FAILED=1` (v21 WP-E): the Scheduled pane's "Send failed" section gets one send
//! the provider refused (with a file, so "Edit and resend" carries it) and one delivered mail
//! Gmail would not file in Sent after 12 tries ("Sent, but not filed in Gmail", Retry).
//! Off by default.

use email_server::db::{Db, now_unix, outbox, outbox_attachments};
use email_server::sender::OutgoingEmail;

pub fn seed(db: &Db) -> anyhow::Result<()> {
    if !std::env::var("DEMO_SEND_FAILED").is_ok_and(|v| v == "1") {
        return Ok(());
    }
    let now = now_unix();
    db.with_conn(|c| {
        let refused = OutgoingEmail {
            from: "me@example.com".into(),
            from_name: "Sam Example".into(),
            to: vec!["maya@studio-north.example".into()],
            cc: vec!["owen@studio-north.example".into()],
            subject: "Floor plan, second draft".into(),
            text: "Hi Maya,\n\nthe second draft is attached; the kitchen wall moved 40 cm.\n\nSam"
                .into(),
            message_id: "<failed-1@demo.example>".into(),
            ..Default::default()
        };
        let id = outbox::enqueue(
            c,
            "me@example.com",
            &serde_json::to_string(&refused)?,
            now - 2 * 3_600,
        )?;
        let pdf = b"%PDF-1.4\n% demo floor plan\n".repeat(40);
        let up = outbox_attachments::insert_pending(
            c,
            "floor-plan-v2.pdf",
            "application/pdf",
            &pdf,
            now,
        )?;
        outbox_attachments::attach(c, &id, &[up.id])?;
        outbox::mark_failed(
            c,
            &id,
            "422: the recipient domain does not accept mail (studio-north.example)",
        )?;

        let delivered = OutgoingEmail {
            from: "me@example.com".into(),
            from_name: "Sam Example".into(),
            to: vec!["billing@harbor-books.example".into()],
            subject: "Invoice 2026-118 paid".into(),
            text: "Hello,\n\ninvoice 2026-118 is paid; the receipt is below.\n\nSam".into(),
            message_id: "<failed-2@demo.example>".into(),
            ..Default::default()
        };
        let id = outbox::enqueue(
            c,
            "me@example.com",
            &serde_json::to_string(&delivered)?,
            now - 9 * 3_600,
        )?;
        // Delivered (provider ok); each failed APPEND also marks it `sent_unarchived`.
        for _ in 0..outbox::MAX_APPEND_TRIES {
            outbox::mark_append_failed(
                c,
                &id,
                "APPEND timed out (IMAP queue full or no ack)",
                now,
            )?;
        }
        Ok(())
    })?;
    Ok(())
}
