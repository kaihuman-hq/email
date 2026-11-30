//! UI demo: serve the app on an in-memory DB seeded with sample (fake) mail.
//! No IMAP, no sending. `DEMO_TOKEN=demo cargo run -p email-server --example demo`
//! then open http://127.0.0.1:8099 and sign in with the token.

use std::sync::Arc;

use email_server::config::Config;
use email_server::db::threads::{NewMessage, set_suggest_feed, upsert_message};
use email_server::db::{Container, Db, now_unix};
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, serve};
use tokio::sync::{broadcast, mpsc};

const CFG: &str = r#"
[server]
auth_token_env = "DEMO_TOKEN"
[gmail]
username = "me@example.com"
[providers.cf]
type = "cloudflare"
account_id = "a"
api_token_env = "DEMO_TOKEN"
[[identities]]
email = "me@example.com"
name = "Sam Example"
provider = "cf"
default = true
"#;

struct Sample {
    thrid: i64,
    c: Container,
    from: (&'static str, &'static str),
    subject: &'static str,
    body: &'static str,
    ago_min: i64,
    read: bool,
    attach: bool,
}

#[allow(clippy::too_many_arguments)] // compact sample table
const fn s(
    thrid: i64,
    c: Container,
    from: (&'static str, &'static str),
    subject: &'static str,
    body: &'static str,
    ago_min: i64,
    read: bool,
    attach: bool,
) -> Sample {
    Sample {
        thrid,
        c,
        from,
        subject,
        body,
        ago_min,
        read,
        attach,
    }
}

fn samples() -> Vec<Sample> {
    use Container::*;
    vec![
        s(
            1,
            Screener,
            ("Nora Lindqvist", "nora@studio-north.example"),
            "Intro: design help for your launch?",
            "Hi Sam, a mutual friend mentioned you might need a hand with the launch visuals. Would a short call next week work?",
            25,
            false,
            false,
        ),
        s(
            2,
            Screener,
            ("The Weekly Byte", "news@weeklybyte.example"),
            "Issue #212: Rust in the browser, again",
            "This week: WASM component model lands, a new HTMX release and five tools we liked.",
            180,
            false,
            false,
        ),
        s(
            3,
            Screener,
            ("", "billing@cloudhost.example"),
            "Your trial ends in 3 days",
            "Upgrade now to keep your projects running without interruption.",
            60 * 26,
            false,
            false,
        ),
        s(
            10,
            NeedsAnswer,
            ("Maya Chen", "maya@acme.example"),
            "Contract draft v3 — comments by Friday?",
            "I've attached the third draft. The main changes are in section 4 (liability) and the payment schedule. Could you take a look before Friday?",
            12,
            false,
            true,
        ),
        s(
            11,
            NeedsAnswer,
            ("Jonas Weber", "jonas@weber.example"),
            "Dinner on Saturday?",
            "We're thinking 7pm at the new place on Elm Street. Are you in?",
            95,
            false,
            false,
        ),
        s(
            12,
            NeedsAnswer,
            ("Priya Raman", "priya@lab.example"),
            "Re: Dataset access for the Q4 study",
            "Thanks! One more question about the retention window — is 90 days enough for your team?",
            60 * 5,
            true,
            false,
        ),
        s(
            13,
            NeedsAnswer,
            ("Leo Martins", "leo@martins.example"),
            "Photos from the hike",
            "Uploaded everything to the shared folder. The ridge shots came out great.",
            60 * 30,
            true,
            true,
        ),
        s(
            14,
            NeedsAnswer,
            ("Accounting", "ap@vendor.example"),
            "Invoice INV-2291 needs approval",
            "Please approve the attached invoice for October services.",
            60 * 24 * 4,
            false,
            true,
        ),
        s(
            20,
            Waiting,
            ("Support", "help@airline.example"),
            "Refund request #88231",
            "We've received your request and will respond within 5 business days.",
            60 * 24 * 2,
            true,
            false,
        ),
        s(
            21,
            Waiting,
            ("Tomás Ruiz", "tomas@ruiz.example"),
            "Re: Apartment viewing",
            "I'll check with the landlord and get back to you.",
            60 * 24 * 6,
            true,
            false,
        ),
        s(
            30,
            Feed,
            ("The Weekly Byte", "news@weeklybyte.example"),
            "Issue #211: Databases are fun again",
            "SQLite everywhere, a look at FTS5 tricks and our favourite CLI tools this month.",
            60 * 24,
            false,
            false,
        ),
        s(
            31,
            Feed,
            ("Design Notes", "hello@designnotes.example"),
            "On calm interfaces",
            "Why the best tools disappear: a short essay on attention and defaults.",
            60 * 24 * 3,
            true,
            false,
        ),
        s(
            32,
            Feed,
            ("Product Hunt Daily", "daily@ph.example"),
            "Today's top launches",
            "A keyboard-first email client, a tiny static site builder and more.",
            60 * 24 * 5,
            true,
            false,
        ),
        s(
            40,
            PaperTrail,
            ("Rail Tickets", "tickets@rail.example"),
            "Your e-ticket: Berlin → Prague",
            "Booking reference QX7-2291. Departure 08:14 from Berlin Hbf.",
            60 * 24,
            true,
            true,
        ),
        s(
            41,
            PaperTrail,
            ("Bank", "noreply@bank.example"),
            "Statement for November is ready",
            "Your monthly statement is now available in online banking.",
            60 * 24 * 9,
            true,
            true,
        ),
        s(
            50,
            Done,
            ("Maya Chen", "maya@acme.example"),
            "Kickoff notes",
            "Thanks everyone — notes and action items below.",
            60 * 24 * 40,
            true,
            false,
        ),
        s(
            51,
            Done,
            ("Jonas Weber", "jonas@weber.example"),
            "Re: Bike repair",
            "All fixed, you can pick it up any time.",
            60 * 24 * 400,
            true,
            false,
        ),
    ]
}

fn seed(db: &Db) -> anyhow::Result<()> {
    let now = now_unix();
    db.with_conn(|conn| {
        let mut id = 1000;
        for x in samples() {
            // Thread 10 gets an earlier message from me plus an HTML reply.
            let msgs: Vec<(String, String, String, Option<String>, i64)> = if x.thrid == 10 {
                vec![
                    (
                        "Sam Example".into(),
                        "me@example.com".into(),
                        "Hi Maya, sending over our notes on draft 2. Mostly small wording fixes.".into(),
                        None,
                        x.ago_min + 60 * 24,
                    ),
                    (
                        x.from.0.into(),
                        x.from.1.into(),
                        x.body.into(),
                        Some(format!(
                            "<p>Hi Sam,</p><p>{}</p><ul><li>Section 4: liability cap</li><li>Payment schedule: net 30</li></ul><p>Thanks,<br>Maya</p>",
                            x.body
                        )),
                        x.ago_min,
                    ),
                ]
            } else {
                vec![(x.from.0.into(), x.from.1.into(), x.body.into(), None, x.ago_min)]
            };
            for (name, addr, text, html, ago) in msgs {
                id += 1;
                let m = NewMessage {
                    gm_msgid: id,
                    gm_thrid: x.thrid,
                    imap_uid: id as u32,
                    message_id_header: format!("<m{id}@demo.example>"),
                    from_addr: addr,
                    from_name: name,
                    to_addrs: vec!["Sam Example <me@example.com>".into()],
                    subject: x.subject.into(),
                    body_text: text,
                    body_html_clean: html,
                    is_read: x.read,
                    has_attachments: x.attach,
                    received_at: now - ago * 60,
                    ..Default::default()
                };
                upsert_message(conn, &m, x.c)?;
            }
            if x.thrid == 2 {
                set_suggest_feed(conn, 2, true)?;
            }
        }
        Ok(())
    })?;
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cfg = Arc::new(Config::from_toml_str(CFG)?);
    let (ui_tx, _) = broadcast::channel(16);
    let (imap_tx, mut imap_rx) = mpsc::channel(64);
    tokio::spawn(async move { while imap_rx.recv().await.is_some() {} });
    let db = Db::open_in_memory()?;
    seed(&db)?;
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db,
        ui_tx,
        imap_tx,
    };
    let addr = std::env::var("DEMO_ADDR").unwrap_or_else(|_| "127.0.0.1:8099".into());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("demo on http://{addr}");
    serve(state, listener, async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await?;
    Ok(())
}
