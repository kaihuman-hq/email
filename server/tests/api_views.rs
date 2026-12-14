//! Mobile v2 list views (`GET /api/v1/list/{view}`, WP-S3): spam, trash, needs-you, label,
//! project. Flat (no stacks), keyset paged without repeats.

mod common;
use common::router;
use std::collections::HashSet;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, trash, workflow as wf};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::web::api::model::{Item, ListPage};
use email_server::workflow::Group;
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

fn add(st: &AppState, id: i64, c: Container, labels: &[&str]) {
    st.db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: format!("s{id}@x.example"),
                from_name: "Ann".into(),
                to_addrs: vec!["me@gmail.com".into()],
                subject: format!("subject {id}"),
                body_text: "hi".into(),
                labels: labels.iter().map(|l| l.to_string()).collect(),
                // Two threads share each timestamp: the id tie-break must hold.
                received_at: 1_700_000_000 + id / 2,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            // A stack key on every thread: the new views never stack.
            wf::set_group(
                conn,
                id,
                Some(&Group {
                    kind: "github".into(),
                    key: "github:a/b".into(),
                    title: "a/b".into(),
                }),
            )?;
            Ok(())
        })
        .unwrap();
}

async fn raw(app: &Router, uri: &str) -> (StatusCode, String) {
    let req = Request::get(uri)
        .header(header::AUTHORIZATION, common::bearer())
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned())
}

async fn page(app: &Router, uri: &str) -> ListPage {
    let (st, b) = raw(app, uri).await;
    assert_eq!(st, StatusCode::OK, "{uri}: {b}");
    serde_json::from_str(&b).unwrap_or_else(|e| panic!("{uri}: {e}: {b}"))
}

/// Every page of `base` with `n=2`: thread ids in order; asserts flat items.
async fn all_ids(app: &Router, base: &str) -> Vec<String> {
    let sep = if base.contains('?') { '&' } else { '?' };
    let mut out = Vec::new();
    let mut after: Option<String> = None;
    let mut pages = 0;
    loop {
        let uri = match &after {
            Some(a) => format!("{base}{sep}n=2&after={a}"),
            None => format!("{base}{sep}n=2"),
        };
        let p = page(app, &uri).await;
        pages += 1;
        assert!(p.items.len() <= 2, "{uri}");
        for i in &p.items {
            match i {
                Item::Thread(t) => out.push(t.id.clone()),
                Item::Stack(_) => panic!("{uri}: views are flat"),
            }
        }
        match p.next {
            Some(n) => after = Some(n),
            None => break,
        }
        assert!(pages < 20, "{uri}: runaway paging");
    }
    let uniq: HashSet<_> = out.iter().collect();
    assert_eq!(uniq.len(), out.len(), "{base}: repeats {out:?}");
    out
}

fn ids(v: &[i64]) -> Vec<String> {
    v.iter().map(i64::to_string).collect()
}

#[tokio::test]
async fn label_and_project_views_page_by_keyset() {
    let (app, st) = ctx();
    for i in 1..=5 {
        add(&st, i, Container::Feed, &["Receipts", "Projects/Acme"]);
    }
    add(&st, 6, Container::Done, &["Other"]);
    assert_eq!(
        all_ids(&app, "/api/v1/list/label?l=Receipts").await,
        ids(&[5, 4, 3, 2, 1])
    );
    let p = page(&app, "/api/v1/list/label?l=Receipts&n=2").await;
    assert_eq!(p.total, 5);
    assert_eq!(
        all_ids(&app, "/api/v1/list/project?p=acme").await,
        ids(&[5, 4, 3, 2, 1])
    );
    let Item::Thread(t) = &page(&app, "/api/v1/list/project?p=Acme").await.items[0] else {
        panic!()
    };
    assert_eq!(t.projects, ["Acme"]);
    // Missing / unknown parameters.
    let (code, b) = raw(&app, "/api/v1/list/label").await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{b}");
    assert!(b.contains(r#""code":"bad_request""#), "{b}");
    let (code, b) = raw(&app, "/api/v1/list/project").await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{b}");
    let (code, _) = raw(&app, "/api/v1/list/project?p=Nope").await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    let (code, _) = raw(&app, "/api/v1/list/label?l=Receipts&after=x").await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn needs_you_and_trash_views_page_by_keyset() {
    let (app, st) = ctx();
    for i in 1..=6 {
        add(&st, i, Container::NeedsAnswer, &[]);
    }
    add(&st, 7, Container::Done, &[]);
    st.db
        .with_conn(|c| {
            for i in [1, 2, 3, 4, 7] {
                wf::set_needs_action(c, i, true)?;
            }
            trash::trash(c, 5)?;
            trash::trash(c, 6)?;
            trash::trash_to(c, 4, email_server::imap::MoveDest::Junk)?;
            Ok(())
        })
        .unwrap();
    // 7 is Done, 4 is reported spam (trashed): neither needs you.
    assert_eq!(
        all_ids(&app, "/api/v1/list/needs-you").await,
        ids(&[3, 2, 1])
    );
    assert_eq!(all_ids(&app, "/api/v1/list/trash").await, ids(&[6, 5]));
    let p = page(&app, "/api/v1/list/trash").await;
    assert_eq!(p.total, 2);
}

#[tokio::test]
async fn spam_view_merges_reported_threads_and_the_gmail_snapshot() {
    let (app, st) = ctx();
    for i in 1..=3 {
        add(&st, i, Container::Feed, &[]);
    }
    st.db
        .with_conn(|c| {
            trash::trash_to(c, 2, email_server::imap::MoveDest::Junk)?;
            trash::trash_to(c, 3, email_server::imap::MoveDest::Junk)?;
            let row = |msgid: i64, thrid: i64, at: i64| wf::SpamRow {
                gm_msgid: msgid,
                gm_thrid: thrid,
                uid: msgid as u32,
                uid_validity: 1,
                from_addr: "x@spam.example".into(),
                from_name: "Spammer".into(),
                subject: format!("win {thrid}"),
                snippet: "cash".into(),
                received_at: at,
            };
            // Thread 3 also sits in the snapshot (shown once); 90 has two messages.
            wf::replace_spam(
                c,
                &[
                    row(300, 3, 1_700_000_001),
                    row(901, 90, 1_700_000_100),
                    row(902, 90, 1_700_000_200),
                    row(910, 91, 1_600_000_000),
                ],
            )?;
            Ok(())
        })
        .unwrap();
    let got = all_ids(&app, "/api/v1/list/spam").await;
    assert_eq!(got, ids(&[90, 3, 2, 91]));
    let p = page(&app, "/api/v1/list/spam").await;
    assert_eq!(p.total, 4);
    let Item::Thread(t) = &p.items[0] else {
        panic!()
    };
    assert_eq!(
        (t.subject.as_str(), t.at, t.from.addr.as_str()),
        ("win 90", 1_700_000_200, "x@spam.example")
    );
}

#[tokio::test]
async fn new_views_need_a_device_token() {
    let (app, st) = ctx();
    common::api_guard(
        &app,
        &st,
        &[
            ("GET", "/api/v1/list/spam"),
            ("GET", "/api/v1/list/trash"),
            ("GET", "/api/v1/list/needs-you"),
            ("GET", "/api/v1/list/label?l=X"),
            ("GET", "/api/v1/list/project?p=X"),
        ],
    )
    .await;
}
