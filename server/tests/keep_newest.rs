//! Notice kinds at ingest (`threads.notice_kind`), their backfill, and the smart-rule action
//! `keep_newest` (zero plan F3).

use email_server::config::Config;
use email_server::db::smart_rules::{self, RuleInput};
use email_server::db::threads;
use email_server::db::workflow::GmailOp;
use email_server::db::{Container, Db};
use email_server::imap::client::FetchedMessage;
use email_server::imap::sync;
use email_server::workflow::smart::{Action, Condition, Conditions, Field, MatchMode, Op};
use rusqlite::Connection;

const CFG: &str = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";

fn fetched(n: u64, from: &str, subject: &str, list: Option<&str>) -> FetchedMessage {
    let list = list.map_or(String::new(), |l| format!("List-ID: {l}\r\n"));
    FetchedMessage {
        uid: n as u32,
        gm_msgid: n,
        gm_thrid: n,
        labels: vec!["\\Inbox".into()],
        flags: vec![],
        internal_date: Some(1_700_000_000 + n as i64 * 100),
        modseq: None,
        raw: Some(
            format!(
                "From: {from}\r\nTo: me@gmail.com\r\nSubject: {subject}\r\n{list}\
                 Message-ID: <{n}@t>\r\n\r\nbody\r\n"
            )
            .into_bytes(),
        ),
        size: None,
    }
}

const GH: &str = "notifications@github.com";
const LIST: &str = "acme/app <app.acme.github.com>";
const MM: &str = "noreply@mediamarkt.de";

fn keep_newest_rule(conn: &Connection) {
    smart_rules::create(
        conn,
        &RuleInput {
            name: "keep newest notice".into(),
            enabled: true,
            conditions: Conditions {
                mode: MatchMode::All,
                conditions: vec![Condition {
                    field: Field::Kind,
                    header: None,
                    op: Op::NotEmpty,
                    value: String::new(),
                    negate: false,
                }],
            },
            actions: vec![Action::KeepNewest],
        },
    )
    .unwrap();
}

fn ingest(conn: &mut Connection, cfg: &Config, f: &FetchedMessage) -> sync::Ingested {
    sync::ingest(conn, cfg, f, false).unwrap()
}

fn container(conn: &Connection, id: i64) -> String {
    threads::get_thread(conn, id).unwrap().unwrap().container
}

fn kind(conn: &Connection, id: i64) -> Option<String> {
    conn.query_row(
        "SELECT notice_kind FROM threads WHERE gm_thrid = ?1",
        [id],
        |r| r.get(0),
    )
    .unwrap()
}

fn setup() -> (Db, Config) {
    (
        Db::open_in_memory().unwrap(),
        Config::from_toml_str(CFG).unwrap(),
    )
}

/// Ingest and put the thread in Needs answer (as triage would for a known sender).
fn arrive(conn: &mut Connection, cfg: &Config, f: &FetchedMessage) -> sync::Ingested {
    let out = ingest(conn, cfg, f);
    threads::set_container(conn, f.gm_thrid as i64, Container::NeedsAnswer).unwrap();
    out
}

#[test]
fn ingest_stores_the_notice_kind() {
    let (db, cfg) = setup();
    db.with_conn(|conn| {
        ingest(
            conn,
            &cfg,
            &fetched(1, GH, "[acme/app] Run failed: CI - main (a1b)", Some(LIST)),
        );
        ingest(
            conn,
            &cfg,
            &fetched(2, MM, "Dein Bestätigungscode: 318204", None),
        );
        ingest(
            conn,
            &cfg,
            &fetched(3, "mia@friends.example", "Your receipt", None),
        );
        assert_eq!(kind(conn, 1).as_deref(), Some("ci"));
        assert_eq!(kind(conn, 2).as_deref(), Some("code"));
        assert_eq!(kind(conn, 3), None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn backfill_fills_kinds_of_older_threads_once() {
    let (db, cfg) = setup();
    db.with_conn(|conn| {
        ingest(
            conn,
            &cfg,
            &fetched(1, MM, "Deine Bestellung wurde versandt", None),
        );
        ingest(
            conn,
            &cfg,
            &fetched(2, "mia@friends.example", "Hallo", None),
        );
        conn.execute("UPDATE threads SET notice_kind = NULL", [])?;
        let me = ["me@gmail.com".to_string()];
        assert!(!email_server::db::notice::backfill(conn, &me, 1)?);
        assert!(email_server::db::notice::backfill(conn, &me, 10)?);
        assert_eq!(kind(conn, 1).as_deref(), Some("shipping"));
        assert_eq!(kind(conn, 2), None);
        // Marker set: a later run does nothing.
        conn.execute("UPDATE threads SET notice_kind = NULL", [])?;
        assert!(email_server::db::notice::backfill(conn, &me, 10)?);
        assert_eq!(kind(conn, 1), None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn ci_ok_after_a_fail_moves_the_fail_to_done() {
    let (db, cfg) = setup();
    db.with_conn(|conn| {
        keep_newest_rule(conn);
        arrive(
            conn,
            &cfg,
            &fetched(1, GH, "[acme/app] Run failed: CI - main (a1b)", Some(LIST)),
        );
        let out = ingest(
            conn,
            &cfg,
            &fetched(
                2,
                GH,
                "[acme/app] Run succeeded: CI - main (d4e)",
                Some(LIST),
            ),
        );
        assert_eq!(container(conn, 1), "done");
        assert_ne!(container(conn, 2), "done");
        // The move is logged as automation (never learned from).
        let rows: Vec<(String, String, String)> = conn
            .prepare("SELECT action, container, via FROM triage_log WHERE gm_thrid = 1")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].0, "done");
        assert_ne!(rows[0].1, "done");
        assert_eq!(rows[0].2, "rule");
        assert!(
            out.ops.iter().any(|o| matches!(
                o,
                GmailOp::Labels {
                    gm_thrid: Some(1),
                    ..
                }
            )),
            "Gmail mirror for the moved thread: {:?}",
            out.ops
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn ci_fail_after_a_fail_moves_nothing() {
    let (db, cfg) = setup();
    db.with_conn(|conn| {
        keep_newest_rule(conn);
        arrive(
            conn,
            &cfg,
            &fetched(1, GH, "[acme/app] Run failed: CI - main (a1b)", Some(LIST)),
        );
        ingest(
            conn,
            &cfg,
            &fetched(2, GH, "[acme/app] Run failed: CI - main (d4e)", Some(LIST)),
        );
        assert_eq!(container(conn, 1), "needs-answer");
        Ok(())
    })
    .unwrap();
}

#[test]
fn shipping_keeps_only_the_newest_of_the_stack() {
    let (db, cfg) = setup();
    db.with_conn(|conn| {
        keep_newest_rule(conn);
        arrive(
            conn,
            &cfg,
            &fetched(1, MM, "Ihre Sendung 4471 wurde versandt", None),
        );
        // Another stack (other sender) is never touched.
        arrive(
            conn,
            &cfg,
            &fetched(
                5,
                "noreply@other.example",
                "Ihre Sendung 9 wurde versandt",
                None,
            ),
        );
        let g1: Option<String> = conn.query_row(
            "SELECT group_key FROM threads WHERE gm_thrid = 1",
            [],
            |r| r.get(0),
        )?;
        assert!(g1.is_some(), "the shipping mail has a stack");
        ingest(
            conn,
            &cfg,
            &fetched(2, MM, "Ihre Sendung 4472 wurde versandt", None),
        );
        assert_eq!(container(conn, 1), "done");
        assert_eq!(container(conn, 5), "needs-answer");
        Ok(())
    })
    .unwrap();
}

#[test]
fn kind_field_and_keep_newest_serialize() {
    let a = serde_json::to_string(&Action::KeepNewest).unwrap();
    assert_eq!(a, r#"{"type":"keep_newest"}"#);
    let f = serde_json::to_string(&Field::Kind).unwrap();
    assert_eq!(f, r#""kind""#);
}
