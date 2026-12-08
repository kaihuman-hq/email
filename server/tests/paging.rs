//! v20 WP-D: list paging (`?offset=`), sidebar Parked group, list roles.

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

fn add(state: &AppState, id: i64, c: Container, from: &str, at: i64) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: from.into(),
                subject: format!("subject {id}"),
                body_text: "hello".into(),
                received_at: at,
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

fn thrids(h: &str) -> Vec<i64> {
    h.split("data-thrid=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next()?.parse().ok())
        .collect()
}

fn fill(state: &AppState, n: i64) {
    for i in 1..=n {
        add(
            state,
            i,
            Container::Done,
            &format!("s{i}@x.com"),
            1_700_000_000 + i,
        );
    }
}

#[tokio::test]
async fn first_page_has_more_tail_and_full_total() {
    let (app, state) = ctx();
    fill(&state, 250);
    let (_, h) = get(&app, "/containers/done").await;
    assert_eq!(thrids(&h).len(), 100, "{}", &h[..300.min(h.len())]);
    assert!(
        h.contains(r#"hx-get="/containers/done?offset=100""#)
            && h.contains(r#"hx-trigger="revealed""#)
            && h.contains(r#"hx-swap="outerHTML""#),
        "more tail"
    );
    assert!(h.contains("100 of 250"), "head count");
}

#[tokio::test]
async fn pages_have_no_overlap_and_last_has_no_tail() {
    let (app, state) = ctx();
    fill(&state, 250);
    let (_, p1) = get(&app, "/containers/done").await;
    let (_, p2) = get(&app, "/containers/done?offset=100").await;
    let (_, p3) = get(&app, "/containers/done?offset=200").await;
    let (a, b, c) = (thrids(&p1), thrids(&p2), thrids(&p3));
    assert_eq!((a.len(), b.len(), c.len()), (100, 100, 50));
    let mut all: Vec<i64> = a.iter().chain(&b).chain(&c).copied().collect();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 250, "no duplicates");
    // Rows only: no list head, a tail only while more exist.
    assert!(!p2.contains("list-head") && p2.contains("offset=200"));
    assert!(
        !p3.contains("li.more") && !p3.contains("class=\"more\"") && !p3.contains("offset=300")
    );
    assert_eq!(b[0], 150, "newest first: page 2 starts at row 101");
}

#[tokio::test]
async fn stacks_do_not_split_across_the_page_border() {
    let (app, state) = ctx();
    for i in 1..=130 {
        add(
            &state,
            i,
            Container::Feed,
            &format!("s{i}@x.com"),
            1_700_000_000 + i,
        );
    }
    // Threads 130 (page 1) and 20, 10 (page 2 by time) share a stack key.
    state
        .db
        .with_conn(|c| {
            c.execute(
                "UPDATE threads SET group_key = 'github:a/b', group_kind = 'github', group_title = 'a/b'
                 WHERE gm_thrid IN (130, 20, 10)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    let (_, p1) = get(&app, "/containers/feed").await;
    let (_, p2) = get(&app, "/containers/feed?offset=100").await;
    let (a, b) = (thrids(&p1), thrids(&p2));
    for id in [130, 20, 10] {
        let n = a.iter().filter(|x| **x == id).count() + b.iter().filter(|x| **x == id).count();
        assert_eq!(n, 1, "thread {id} appears once");
    }
    // The older members sit in the newest member's stack on page 1, not on page 2.
    assert!(a.contains(&10) && a.contains(&20) && !b.contains(&10) && !b.contains(&20));
    assert_eq!(a.len() + b.len(), 130, "every thread exactly once");
}

#[tokio::test]
async fn needs_action_and_label_pages() {
    let (app, state) = ctx();
    for i in 1..=130 {
        add(
            &state,
            i,
            Container::Feed,
            &format!("s{i}@x.com"),
            1_700_000_000 + i,
        );
    }
    state
        .db
        .with_conn(|c| {
            c.execute("UPDATE threads SET needs_action = 1", [])?;
            Ok(())
        })
        .unwrap();
    let (_, p1) = get(&app, "/view/needs-action").await;
    let (_, p2) = get(&app, "/view/needs-action?offset=100").await;
    assert_eq!((thrids(&p1).len(), thrids(&p2).len()), (100, 30));
    assert!(p1.contains("offset=100") && !p2.contains("offset=200"));
}

#[tokio::test]
async fn sidebar_parked_group() {
    let (app, state) = ctx();
    let (_, h) = get(&app, "/sidebar").await;
    for l in ["Set aside", "Snoozed", "Scheduled"] {
        assert!(h.contains(l), "{l}");
    }
    assert!(
        !h.contains("Send failed") && !h.contains("Sync problems"),
        "absent at zero"
    );
    add(&state, 1, Container::Done, "a@x.com", 1_700_000_000);
    state
        .db
        .with_conn(|c| {
            c.execute(
                "INSERT INTO outbox (id, from_identity, payload_json, send_at, status, attempts)
                 VALUES ('o1', 'x', '{}', 1, 'failed', 5)",
                [],
            )?;
            c.execute(
                "UPDATE threads SET pinned = 1, snoozed_until = 4102444800",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    let (_, h) = get(&app, "/sidebar").await;
    assert!(h.contains("Send failed"), "{h}");
    assert!(h.contains(r#"data-parked="aside""#) && h.contains(r#"data-parked="snoozed""#));
}

#[tokio::test]
async fn rows_are_options_in_a_listbox() {
    let (app, state) = ctx();
    fill(&state, 5);
    let (_, h) = get(&app, "/containers/done").await;
    assert!(
        h.contains(r#"role="listbox""#) && h.contains(r#"tabindex="0""#),
        "{h}"
    );
    assert_eq!(h.matches(r#"role="option""#).count(), 5);
    assert_eq!(h.matches(r#"aria-selected="true""#).count(), 1);
    let ids: Vec<&str> = h
        .split(r#"role="option" id=""#)
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .collect();
    assert_eq!(ids.len(), 5, "{h}");
    let mut u = ids.clone();
    u.sort_unstable();
    u.dedup();
    assert_eq!(u.len(), 5);
}

#[tokio::test]
async fn search_refresh_keeps_scrolled_rows_with_limit() {
    let (app, state) = ctx();
    fill(&state, 250);
    // `more.ts` asks a refresh of a scrolled list for `limit` rows; search honours it.
    let (_, h) = get(&app, "/search?q=subject&limit=200").await;
    assert_eq!(thrids(&h).len(), 200);
    assert!(h.contains("offset=200"), "tail continues after the window");
    let (_, p) = get(&app, "/search?q=subject&offset=200&limit=200").await;
    assert_eq!(thrids(&p).len(), 50, "offset pages stay PAGE-sized");
}
