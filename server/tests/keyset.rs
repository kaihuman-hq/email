//! fix WP-1: keyset list paging (`?after=<last_message_at>.<gm_thrid>`).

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

/// The `hx-get` of the page's `li.more` tail (HTML-unescaped), if any.
fn tail_url(h: &str) -> Option<String> {
    let i = h.find("<li class=\"more\"")?;
    let s = &h[i..];
    let j = s.find("hx-get=\"")? + 8;
    let u = &s[j..];
    Some(u[..u.find('"')?].replace("&amp;", "&"))
}

/// Every page from `first` on, following tails; thread ids in order.
async fn walk(app: &Router, first: &str) -> (Vec<i64>, Vec<String>) {
    let (mut ids, mut urls) = (Vec::new(), Vec::new());
    let (_, mut h) = get(app, first).await;
    ids.extend(thrids(&h));
    while let Some(u) = tail_url(&h) {
        urls.push(u.clone());
        h = get(app, &u).await.1;
        ids.extend(thrids(&h));
        assert!(urls.len() < 20, "endless tails");
    }
    (ids, urls)
}

fn set_container(state: &AppState, ids: &[i64], c: &str) {
    state
        .db
        .with_conn(|conn| {
            for id in ids {
                conn.execute(
                    "UPDATE threads SET container = ?1 WHERE gm_thrid = ?2",
                    rusqlite::params![c, id],
                )?;
            }
            Ok(())
        })
        .unwrap();
}

#[tokio::test]
async fn container_tail_is_a_keyset_cursor() {
    let (app, state) = ctx();
    fill(&state, 250);
    let (_, h) = get(&app, "/containers/done").await;
    let u = tail_url(&h).expect("tail");
    assert!(u.contains("after=1700000151.151"), "{u}");
    assert!(!u.contains("offset="), "{u}");
    let (ids, urls) = walk(&app, "/containers/done").await;
    assert_eq!(urls.len(), 2);
    let want: Vec<i64> = (1..=250).rev().collect();
    assert_eq!(ids, want, "every thread once, newest first");
}

#[tokio::test]
async fn own_removals_and_new_mail_neither_skip_nor_repeat() {
    let (app, state) = ctx();
    fill(&state, 250);
    let (_, h) = get(&app, "/containers/done").await;
    let u = tail_url(&h).unwrap();
    // Ten rows of page 1 leave Done (own action), new mail arrives on top.
    set_container(&state, &(241..=250).collect::<Vec<_>>(), "feed");
    for i in 300..305 {
        add(&state, i, Container::Done, "n@x.com", 1_800_000_000 + i);
    }
    let (_, p2) = get(&app, &u).await;
    let b = thrids(&p2);
    assert_eq!(
        b.first(),
        Some(&150),
        "page 2 starts after the last row seen"
    );
    assert_eq!(b.len(), 100);
    // A thread that stays (To do from Done) does not shift anything either.
    let (_, p2b) = get(&app, &u).await;
    assert_eq!(thrids(&p2b), b);
}

#[tokio::test]
async fn keyset_stacks_do_not_split_across_the_page_border() {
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
            c.execute(
                "UPDATE threads SET group_key = 'github:a/b', group_kind = 'github', group_title = 'a/b'
                 WHERE gm_thrid IN (130, 20, 10)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    let (mut ids, urls) = walk(&app, "/containers/feed").await;
    assert_eq!(urls.len(), 1);
    assert!(urls[0].contains("after="), "{}", urls[0]);
    ids.sort_unstable();
    assert_eq!(
        ids,
        (1..=130).collect::<Vec<_>>(),
        "every thread exactly once"
    );
}

#[tokio::test]
async fn keyset_needs_action_label_and_zen() {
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
            c.execute(
                "INSERT INTO thread_labels (gm_thrid, label) SELECT gm_thrid, 'L' FROM threads",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    let want: Vec<i64> = (1..=130).rev().collect();
    for first in ["/view/needs-action", "/view/label?label=L", "/zen"] {
        let (ids, urls) = walk(&app, first).await;
        // 100 rows per list page, 30 per zen group (fix2).
        assert_eq!(urls.len(), if first == "/zen" { 4 } else { 1 }, "{first}");
        assert!(
            urls.iter().all(|u| u.contains("after=1700000")),
            "{first}: {urls:?}"
        );
        assert_eq!(ids, want, "{first}");
    }
    // A removal between pages does not skip the next row.
    let (_, h) = get(&app, "/view/needs-action").await;
    let u = tail_url(&h).unwrap();
    state
        .db
        .with_conn(|c| {
            c.execute(
                "UPDATE threads SET needs_action = 0 WHERE gm_thrid > 100",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    assert_eq!(thrids(&get(&app, &u).await.1).first(), Some(&30));
}

#[tokio::test]
async fn old_offset_tails_still_work() {
    let (app, state) = ctx();
    fill(&state, 250);
    let (_, p2) = get(&app, "/containers/done?offset=100").await;
    assert_eq!(thrids(&p2).first(), Some(&150));
    assert!(tail_url(&p2).unwrap().contains("after="));
}

#[tokio::test]
async fn bad_cursor_is_400() {
    let (app, state) = ctx();
    fill(&state, 5);
    assert_eq!(
        get(&app, "/containers/done?after=x").await.0,
        StatusCode::BAD_REQUEST
    );
}

fn stack(state: &AppState, ids: &[i64]) {
    state
        .db
        .with_conn(|c| {
            for id in ids {
                c.execute(
                    "UPDATE threads SET group_key = 'github:a/b', group_kind = 'github', group_title = 'a/b'
                     WHERE gm_thrid = ?1",
                    [id],
                )?;
            }
            Ok(())
        })
        .unwrap();
}

/// One more message on thread `thrid` (new `gm_msgid`), newest of everything.
fn add_message(state: &AppState, thrid: i64, msgid: i64, at: i64, c: Container) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: msgid,
                gm_thrid: thrid,
                imap_uid: msgid as u32,
                message_id_header: format!("<m{msgid}@x>"),
                from_addr: "s@x.com".into(),
                subject: format!("subject {thrid}"),
                body_text: "more".into(),
                received_at: at,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

/// fix2: a new mail joins a stack whose older members are not paged in yet (page 1 was loaded
/// before it arrived): the next tail still shows those members, not nothing.
#[tokio::test]
async fn new_mail_in_an_unpaged_stack_does_not_hide_its_older_members() {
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
    stack(&state, &[20, 10, 5]);
    let (_, p1) = get(&app, "/containers/feed").await;
    assert!(
        ![20, 10, 5].iter().any(|i| thrids(&p1).contains(i)),
        "stack is below page 1"
    );
    let tail = tail_url(&p1).expect("tail");
    assert!(tail.contains("asof="), "{tail}");
    // Mail arrives: a new thread in the same stack, newer than everything.
    add(&state, 200, Container::Feed, "n@x.com", 1_700_001_000);
    stack(&state, &[200]);
    let (st, p2) = get(&app, &tail).await;
    assert_eq!(st, StatusCode::OK);
    let ids = thrids(&p2);
    for i in [20, 10, 5] {
        assert!(ids.contains(&i), "{i} missing from {ids:?}");
    }
    // The rest of the window is untouched: every old thread below the cursor once.
    let mut below: Vec<i64> = ids
        .iter()
        .copied()
        .filter(|i| *i <= 30 && ![20, 10, 5].contains(i))
        .collect();
    below.sort_unstable();
    below.dedup();
    assert_eq!(below.len(), 27);
}

/// fix3: a tail never shows threads with mail newer than page 1's read (a stack's new head, or an
/// old member that got new mail); they come back on top at the next refresh. Everything else
/// appears exactly once across page 1 and the tails.
#[tokio::test]
async fn asof_tail_drops_threads_with_newer_mail() {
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
    stack(&state, &[20, 10, 5]);
    let (_, p1) = get(&app, "/containers/feed").await;
    let tail = tail_url(&p1).expect("tail");
    add(&state, 200, Container::Feed, "n@x.com", 1_700_001_000);
    stack(&state, &[200]);
    add_message(&state, 10, 9002, 1_700_001_001, Container::Feed);
    let (_, p2) = get(&app, &tail).await;
    let ids = thrids(&p2);
    assert!(!ids.contains(&200), "new head in tail: {ids:?}");
    assert!(!ids.contains(&10), "thread with new mail in tail: {ids:?}");
    for i in [20, 5] {
        assert!(ids.contains(&i), "{i} missing: {ids:?}");
    }
    let mut all = thrids(&p1);
    all.extend(ids);
    let n = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!(n, all.len(), "a thread repeated");
    // Everything old except the thread with new mail is shown once.
    assert_eq!(all.len(), 129);
}

/// fix3: needs-action / label / zen lists are flat (no stack heads), so their keyset tails need
/// no `asof`: a thread with new mail only leaves the window, nothing is repeated or hidden.
#[tokio::test]
async fn needs_action_label_zen_tails_are_flat_without_asof() {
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
    stack(&state, &(1..=130).collect::<Vec<_>>());
    state
        .db
        .with_conn(|c| {
            c.execute("UPDATE threads SET needs_action = 1", [])?;
            c.execute(
                "INSERT INTO thread_labels (gm_thrid, label) SELECT gm_thrid, 'L' FROM threads",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    for first in ["/view/needs-action", "/view/label?label=L", "/zen"] {
        let (ids, urls) = walk(&app, first).await;
        assert_eq!(ids.len(), 130, "{first}");
        assert!(
            urls.iter().all(|u| !u.contains("asof=")),
            "{first}: {urls:?}"
        );
        let (_, h) = get(&app, first).await;
        assert!(!h.contains("stack-head"), "{first} grouped");
    }
}

/// The other way round: the stack was on page 1 (its newest member), then an old member of it
/// gets new mail. The tail must not show the stack's older members again.
#[tokio::test]
async fn new_mail_in_a_paged_stack_does_not_repeat_its_members() {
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
    stack(&state, &[130, 20, 10]);
    let (_, p1) = get(&app, "/containers/feed").await;
    let first = thrids(&p1);
    assert!(
        [130, 20, 10].iter().all(|i| first.contains(i)),
        "stack pulled onto page 1: {first:?}"
    );
    let tail = tail_url(&p1).expect("tail");
    // New mail on the stack's head thread and on an older member.
    add_message(&state, 130, 9001, 1_700_001_000, Container::Feed);
    add_message(&state, 10, 9002, 1_700_001_001, Container::Feed);
    let (_, p2) = get(&app, &tail).await;
    let ids = thrids(&p2);
    for i in [130, 20, 10] {
        assert!(!ids.contains(&i), "{i} repeated: {ids:?}");
    }
}

/// fix3: an old thread that got a new message id with an OLD date (backfill, spam -> inbox
/// refetch, move-in) sorts in the tail where it was; it appears there exactly once.
#[tokio::test]
async fn old_thread_with_new_id_and_old_date_stays_in_the_tail() {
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
    let (_, p1) = get(&app, "/containers/feed").await;
    let tail = tail_url(&p1).expect("tail");
    add_message(&state, 3, 9100, 1_699_000_000, Container::Feed);
    let (_, p2) = get(&app, &tail).await;
    let ids = thrids(&p2);
    assert_eq!(ids.iter().filter(|i| **i == 3).count(), 1, "{ids:?}");
    let mut all = thrids(&p1);
    all.extend(ids);
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 130);
}
