//! Today view (`GET /today`, v21 WP-B).

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn ctx() -> (Router, AppState) {
    let toml = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";
    let cfg = Arc::new(Config::from_toml_str(toml).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, imap_rx) = mpsc::channel(64);
    // Keep the receiver alive: handlers may queue Gmail commands.
    std::mem::forget(imap_rx);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    (router(state.clone()), state)
}

fn add(state: &AppState, id: i64, c: Container) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: format!("s{id}@x.com"),
                subject: format!("zebra subject {id}"),
                body_text: "hello zebra".into(),
                received_at: 1_700_000_000 + id,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

async fn get(app: &Router, uri: &str) -> (StatusCode, String) {
    let req = Request::get(uri)
        .header(header::COOKIE, common::cookie())
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned())
}

fn set(state: &AppState, id: i64, sql: &str) {
    state
        .db
        .with_conn(|c| {
            c.execute(
                &format!("UPDATE threads SET {sql} WHERE gm_thrid = ?1"),
                [id],
            )?;
            Ok(())
        })
        .unwrap();
}

fn add_from(state: &AppState, id: i64, c: Container, from: &str) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: from.into(),
                subject: format!("zebra subject {id}"),
                body_text: "hello".into(),
                received_at: 1_700_000_000 + id,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

fn section<'a>(h: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!(r#"data-quad="{key}""#);
    let s = h.split(&pat).nth(1)?;
    Some(s.split("</section>").next().unwrap())
}

fn day_start() -> i64 {
    email_server::db::now_unix().div_euclid(86_400) * 86_400
}

#[tokio::test]
async fn today_sections_in_order_and_empty_ones_absent() {
    let (app, state) = ctx();
    for id in 1..=2 {
        add(&state, id, Container::NeedsAnswer);
        set(&state, id, "needs_action = 1");
    }
    add(&state, 3, Container::Done);
    state
        .db
        .with_conn(|c| {
            c.execute(
                "INSERT INTO thread_labels (gm_thrid, label) VALUES (3, 'To do')",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    add(&state, 4, Container::Done);
    set(&state, 4, &format!("remind_at = {}", day_start() + 60));
    add_from(&state, 5, Container::Waiting, "me@gmail.com");
    // Needs answer mail someone sent long ago, not flagged: a reply I owe (zero round 3).
    add_from(&state, 6, Container::NeedsAnswer, "ann@x.com");
    let (st, h) = get(&app, "/today?tzo=0").await;
    assert_eq!(st, StatusCode::OK);
    let pos = |k: &str| {
        h.find(&format!(r#"data-quad="{k}""#))
            .unwrap_or_else(|| panic!("{k}: {h}"))
    };
    assert!(pos("needs") < pos("todo") && pos("todo") < pos("due") && pos("due") < pos("owed"));
    assert!(pos("owed") < pos("stale"));
    let owed = section(&h, "owed").unwrap();
    assert!(owed.contains(r#"data-thrid="6""#) && owed.contains("Replies you owe"));
    assert!(owed.contains(" days\""), "age note: {owed}");
    assert!(
        !owed.contains(r#"data-thrid="1""#),
        "shown under Needs you already"
    );
    assert!(section(&h, "needs").unwrap().contains(r#"data-thrid="1""#));
    assert!(
        section(&h, "due").unwrap().contains("reminder 00:01"),
        "{h}"
    );
    assert!(section(&h, "stale").unwrap().contains(r#"data-thrid="5""#));
    // No calendar connected: no Agenda section. No problems: no Problems section.
    assert!(!h.contains("today-agenda") && !h.contains("today-problems"));
    // Rows are ordinary rows: the browser adds the actions from `data-container` (v21 WP-D).
    assert!(
        h.contains(r#"class="thread-row"#) && h.contains("data-container="),
        "{h}"
    );
    // Sections left empty are not rendered at all.
    let (app2, state2) = ctx();
    add(&state2, 1, Container::NeedsAnswer);
    set(&state2, 1, "needs_action = 1");
    let (_, h2) = get(&app2, "/today?tzo=0").await;
    assert!(h2.contains(r#"data-quad="needs""#));
    for k in ["todo", "due", "owed", "stale"] {
        assert!(!h2.contains(&format!(r#"data-quad="{k}""#)), "{k}");
    }
}

#[tokio::test]
async fn today_caps_at_twenty_with_all_n_and_unique_ids() {
    let (app, state) = ctx();
    for id in 1..=25 {
        add(&state, id, Container::NeedsAnswer);
        set(&state, id, "needs_action = 1");
    }
    // Also a to-do and due today: it shows once, in the first section.
    state
        .db
        .with_conn(|c| {
            c.execute(
                "INSERT INTO thread_labels (gm_thrid, label) VALUES (1, 'To do')",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    set(&state, 1, &format!("remind_at = {}", day_start() + 60));
    let (_, h) = get(&app, "/today?tzo=0").await;
    let needs = section(&h, "needs").unwrap();
    assert_eq!(needs.matches(r#"data-thrid=""#).count(), 20, "cap");
    assert!(needs.contains("All 25"), "{needs}");
    assert!(!h.contains(r#"data-quad="todo""#) && !h.contains(r#"data-quad="due""#));
    let ids: Vec<&str> = h
        .split(r#" id=""#)
        .skip(1)
        .map(|s| s.split('"').next().unwrap())
        .collect();
    let mut u = ids.clone();
    u.sort_unstable();
    u.dedup();
    assert_eq!(u.len(), ids.len(), "duplicate ids: {ids:?}");
    assert!(h.contains(r#"role="option""#) || h.contains("<li id="));
}

#[tokio::test]
async fn today_follows_the_browser_day() {
    let (app, state) = ctx();
    add(&state, 1, Container::Done);
    // 00:30 UTC today. Locally that is today at tzo 0 and yesterday at tzo -840 + 15 h shift.
    set(
        &state,
        1,
        &format!("snoozed_until = {}", day_start() + 1800),
    );
    let (_, a) = get(&app, "/today?tzo=0").await;
    assert!(
        section(&a, "due").is_some_and(|s| s.contains("wakes 00:30")),
        "{a}"
    );
    let (_, b) = get(&app, "/today?tzo=-840").await;
    // UTC+14: the local day is 14 h ahead; 00:30 UTC is 14:30 local and may or may not fall in it.
    let now = email_server::db::now_unix();
    let local_start = (now + 840 * 60).div_euclid(86_400) * 86_400 - 840 * 60;
    let inside = (local_start..local_start + 86_400).contains(&(day_start() + 1800));
    assert_eq!(section(&b, "due").is_some(), inside, "{b}");
}

#[tokio::test]
async fn today_empty_state_when_nothing_is_due() {
    let (app, _) = ctx();
    let (st, h) = get(&app, "/today?tzo=0").await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        h.contains("Nothing needs you today") && !h.contains(r#"data-quad="#),
        "{h}"
    );
}

#[tokio::test]
async fn today_is_in_the_sidebar() {
    let (app, _) = ctx();
    let (_, h) = get(&app, "/sidebar").await;
    assert!(h.contains(r##"href="#today""##) && h.contains(r#"hx-get="/today""#));
}

#[tokio::test]
async fn today_totals_do_not_count_a_thread_twice() {
    let (app, state) = ctx();
    add(&state, 1, Container::NeedsAnswer);
    set(&state, 1, "needs_action = 1");
    set(&state, 1, &format!("remind_at = {}", day_start() + 60));
    let (_, h) = get(&app, "/today?tzo=0").await;
    // Shown once (Needs you); Due today has nothing left and is absent; head says 1.
    assert!(!h.contains(r#"data-quad="due""#), "{h}");
    assert!(h.contains("1 needs you") && !h.contains("due today"), "{h}");
}
