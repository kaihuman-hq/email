//! Mobile API read side (`/api/v1`, WP-S1): home, list, screener, thread, html, search,
//! identities and the aliases.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, workflow as wf};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::web::api::model::{
    Home, IdentityList, Item, ListPage, SearchOut, SenderList, ThreadDoc,
};
use email_server::workflow::Group;
use http_body_util::BodyExt;
use serde::de::DeserializeOwned;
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

fn add(state: &AppState, id: i64, c: Container, from: &str, html: Option<&str>) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: from.into(),
                from_name: "Ann Lee".into(),
                to_addrs: vec!["me@gmail.com".into()],
                subject: format!("zebra subject {id}"),
                body_text: "hello zebra".into(),
                body_html_clean: html.map(Into::into),
                received_at: 1_700_000_000 + id,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

fn stack(state: &AppState, ids: &[i64]) {
    state
        .db
        .with_conn(|c| {
            for &i in ids {
                wf::set_group(
                    c,
                    i,
                    Some(&Group {
                        kind: "github".into(),
                        key: "github:a/b".into(),
                        title: "a/b".into(),
                    }),
                )?;
            }
            Ok(())
        })
        .unwrap();
}

async fn raw(app: &Router, uri: &str) -> (StatusCode, header::HeaderMap, String) {
    let req = Request::get(uri)
        .header(header::AUTHORIZATION, common::bearer())
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let (st, h) = (res.status(), res.headers().clone());
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, h, String::from_utf8_lossy(&body).into_owned())
}

async fn json<T: DeserializeOwned>(app: &Router, uri: &str) -> T {
    let (st, _, b) = raw(app, uri).await;
    assert_eq!(st, StatusCode::OK, "{uri}: {b}");
    serde_json::from_str(&b).unwrap_or_else(|e| panic!("{uri}: {e}: {b}"))
}

const HTML: &str = r#"<p>Hi</p><img src="data:x" data-src="https://img.example/a.png"><img src="data:x" data-src="https://u1.list-manage.com/track/open.php?u=1" width="1" height="1">"#;

#[tokio::test]
async fn meta_is_not_demo_outside_mock_and_needs_no_session_state() {
    let (app, _) = ctx();
    let v: serde_json::Value = json(&app, "/api/v1/meta").await;
    assert_eq!(v["api"], 1);
    assert_eq!(v["demo"], false);
}

#[tokio::test]
async fn api_needs_a_session() {
    let (app, _) = ctx();
    let req = Request::get("/api/v1/home").body(Body::empty()).unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_ne!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn list_pages_by_keyset_and_stacks_do_not_split() {
    let (app, st) = ctx();
    for i in 1..=5 {
        add(&st, i, Container::Feed, &format!("s{i}@x.com"), None);
    }
    stack(&st, &[2, 3, 4]);
    let p: ListPage = json(&app, "/api/v1/list/feed?n=2").await;
    // Newest first: thread 5, then the stack (newest member 4); 1 is on the next page.
    assert_eq!(p.items.len(), 2);
    assert!(matches!(&p.items[0], Item::Thread(t) if t.id == "5"));
    let Item::Stack(s) = &p.items[1] else {
        panic!("{:?}", p.items[1])
    };
    assert_eq!(
        (s.n, s.key.as_str(), s.newest.id.as_str()),
        (3, "github:a/b", "4")
    );
    assert_eq!(p.total, 5);
    let next = p.next.clone().expect("more");
    let p2: ListPage = json(
        &app,
        &format!("/api/v1/list/feed?n=2&after={next}&asof={}", p.asof),
    )
    .await;
    assert_eq!(p2.items.len(), 1);
    assert!(matches!(&p2.items[0], Item::Thread(t) if t.id == "1"));
    assert!(p2.next.is_none());
    // The stack's own threads, flat.
    let m: ListPage = json(&app, "/api/v1/list/feed?stack=github:a/b").await;
    let ids: Vec<_> = m
        .items
        .iter()
        .map(|i| match i {
            Item::Thread(t) => t.id.clone(),
            Item::Stack(_) => "stack".into(),
        })
        .collect();
    assert_eq!(ids, ["4", "3", "2"]);
    let (code, _, b) = raw(&app, "/api/v1/list/nope").await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert!(b.contains(r#""code":"bad_view""#), "{b}");
}

#[tokio::test]
async fn parked_views_page_by_position() {
    let (app, st) = ctx();
    for i in 1..=3 {
        add(&st, i, Container::Done, "a@x.com", None);
    }
    st.db
        .with_conn(|c| {
            c.execute("UPDATE threads SET pinned = 1", [])?;
            Ok(())
        })
        .unwrap();
    let p: ListPage = json(&app, "/api/v1/list/set-aside?n=2").await;
    assert_eq!(
        (p.items.len(), p.next.as_deref(), p.total),
        (2, Some("2"), 3)
    );
    let p: ListPage = json(&app, "/api/v1/list/set-aside?n=2&after=2").await;
    assert_eq!((p.items.len(), p.next), (1, None));
    let Item::Thread(t) = &p.items[0] else {
        panic!()
    };
    assert!(t.state.aside);
}

#[tokio::test]
async fn thread_doc_does_not_mark_read_and_flags_images_and_trackers() {
    let (app, st) = ctx();
    add(&st, 7, Container::NeedsAnswer, "ann@x.com", Some(HTML));
    let d: ThreadDoc = json(&app, "/api/v1/threads/7").await;
    assert_eq!(d.thread.id, "7");
    assert_eq!(d.messages.len(), 1);
    let m = &d.messages[0];
    assert_eq!((m.id.as_str(), m.text.as_str()), ("7", "hello zebra"));
    assert!(m.has_html && m.blocked_images && !m.show_html);
    assert_eq!(m.trackers, ["u1.list-manage.com"]);
    assert_eq!(d.reply.from, "me@gmail.com");
    assert_eq!(d.reply.to, ["ann@x.com"]);
    assert_eq!(d.reply.subject, "Re: zebra subject 7");
    let unread: i64 = st
        .db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT unread_count FROM threads WHERE gm_thrid = 7",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(unread, 1, "reading through the API must not mark read");
    let (code, _, _) = raw(&app, "/api/v1/threads/999").await;
    assert_eq!(code, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn message_html_blocks_then_loads_images() {
    let (app, st) = ctx();
    add(&st, 7, Container::NeedsAnswer, "ann@x.com", Some(HTML));
    let (c, h, b) = raw(&app, "/api/v1/messages/7/html").await;
    assert_eq!(c, StatusCode::OK);
    assert!(
        h[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    assert!(
        h[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    assert!(
        !b.contains("img.example/a.png\" ") || b.contains("data-src"),
        "{b}"
    );
    assert!(b.contains("data-src=\"https://img.example/a.png\""), "{b}");
    let (_, h, b) = raw(&app, "/api/v1/messages/7/html?images=1").await;
    assert!(b.contains("<img src=\"https://img.example/a.png\""), "{b}");
    assert!(!b.contains("list-manage.com"), "tracker stays out: {b}");
    assert!(
        h[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("https:")
    );
    let (c, _, _) = raw(&app, "/api/v1/messages/999/html").await;
    assert_eq!(c, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn screener_groups_threads_by_sender() {
    let (app, st) = ctx();
    add(&st, 1, Container::Screener, "new@x.com", None);
    add(&st, 2, Container::Screener, "new@x.com", None);
    add(&st, 3, Container::Screener, "other@y.org", None);
    let s: SenderList = json(&app, "/api/v1/screener").await;
    assert_eq!(s.senders.len(), 2);
    let n = s.senders.iter().find(|x| x.addr == "new@x.com").unwrap();
    assert_eq!(
        (n.domain.as_str(), n.thread_ids.len(), n.subjects.len()),
        ("x.com", 2, 2)
    );
    assert_eq!(n.tile.ring, "lo");
}

#[tokio::test]
async fn home_counts_sections_and_screener() {
    let (app, st) = ctx();
    add(&st, 1, Container::NeedsAnswer, "a@x.com", None);
    add(&st, 2, Container::Screener, "b@x.com", None);
    st.db
        .with_conn(|c| {
            wf::set_needs_action(c, 1, true)?;
            Ok(())
        })
        .unwrap();
    let h: Home = json(&app, "/api/v1/home?tzo=0").await;
    assert_eq!(h.counts["screener"].total, 1);
    assert_eq!(h.counts["needs-answer"].unread, 1);
    assert_eq!(h.needs_you, 1);
    assert_eq!(h.open, 2);
    assert_eq!(h.screener.senders, 1);
    assert_eq!(h.screener.tiles.len(), 1);
    assert!(h.sync.backfill_done);
    let s = h.sections.iter().find(|s| s.key == "needs-you").unwrap();
    assert_eq!((s.total, s.items.len()), (1, 1));
}

#[tokio::test]
async fn search_returns_marked_excerpts_and_pages() {
    let (app, st) = ctx();
    for i in 1..=3 {
        add(&st, i, Container::Done, "a@x.com", None);
    }
    let o: SearchOut = json(&app, "/api/v1/search?q=zebra").await;
    assert_eq!(o.items.len(), 3);
    assert!(
        o.items[0]
            .excerpt
            .as_deref()
            .unwrap_or("")
            .contains("<mark>"),
        "{:?}",
        o.items[0]
    );
    let o: SearchOut = json(&app, "/api/v1/search?q=").await;
    assert!(o.items.is_empty() && o.next.is_none());
}

#[tokio::test]
async fn identities_list_the_gmail_account_first() {
    let (app, _) = ctx();
    let l: IdentityList = json(&app, "/api/v1/identities").await;
    assert_eq!(l.identities[0].addr, "me@gmail.com");
    assert_eq!(l.identities[0].via, "Gmail");
    assert!(l.identities[0].default);
}

#[tokio::test]
async fn aliases_reach_the_web_handlers() {
    let (app, _) = ctx();
    let p: serde_json::Value = json(&app, "/api/v1/prefs.json").await;
    assert!(p.is_object());
    let (c, _, _) = raw(&app, "/api/v1/drafts").await;
    assert!(c == StatusCode::OK || c == StatusCode::NO_CONTENT, "{c}");
    let (c, _, b) = raw(&app, "/api/v1/contacts/suggest?q=a").await;
    assert_eq!(c, StatusCode::OK, "{b}");
}

async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    ctype: &str,
    body: &str,
) -> (StatusCode, String) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, common::bearer())
        .header(header::CONTENT_TYPE, ctype)
        .body(Body::from(body.to_owned()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

#[tokio::test]
async fn upload_zero_tick_and_events_aliases() {
    let (app, _) = ctx();
    let (st, b) = send(
        &app,
        "POST",
        "/api/v1/uploads?name=a.txt",
        "text/plain",
        "hi",
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    let id = serde_json::from_str::<serde_json::Value>(&b).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (st, b) = send(
        &app,
        "DELETE",
        &format!("/api/v1/uploads/{id}"),
        "text/plain",
        "",
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    let day = email_server::db::zero::day_str(email_server::db::zero::utc_day(
        email_server::db::now_unix(),
    ));
    let (st, b) = send(
        &app,
        "POST",
        "/api/v1/zero/tick",
        "application/x-www-form-urlencoded",
        &format!("day={day}"),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    assert!(
        serde_json::from_str::<serde_json::Value>(&b)
            .unwrap()
            .is_object()
    );
    let req = Request::get("/api/v1/events")
        .header(header::AUTHORIZATION, common::bearer())
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        res.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
}

fn add_mail(state: &AppState, id: i64, from: &str, subject: &str, body: &str) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: from.into(),
                from_name: "Bot".into(),
                to_addrs: vec!["me@gmail.com".into()],
                subject: subject.into(),
                body_text: body.into(),
                received_at: 1_700_000_000 + id,
                ..Default::default()
            };
            upsert_message(conn, &m, Container::Feed)?;
            Ok(())
        })
        .unwrap();
}

#[tokio::test]
async fn rows_carry_dev_details_and_sender_category() {
    let (app, st) = ctx();
    add_mail(
        &st,
        1,
        "notifications@github.com",
        "[acme/api] Add retries (PR #482)",
        "Pull request merged by bob",
    );
    add_mail(
        &st,
        2,
        "support@npmjs.com",
        "Successfully published @acme/ui@2.0.1",
        "",
    );
    add_mail(
        &st,
        3,
        "no-reply@crates.io",
        "crates.io: Successfully published foo@0.3.0",
        "",
    );
    add_mail(&st, 4, "ann@x.com", "Lunch?", "hi");
    let p: ListPage = json(&app, "/api/v1/list/feed").await;
    let by = |id: &str| -> email_server::web::api::model::Thread {
        p.items
            .iter()
            .find_map(|i| match i {
                Item::Thread(t) if t.id == id => Some(t.clone()),
                _ => None,
            })
            .unwrap()
    };
    let gh = by("1").dev.expect("github dev");
    assert_eq!(
        (
            gh.source.as_str(),
            gh.repo.as_deref(),
            gh.kind.as_str(),
            gh.status.as_str()
        ),
        ("github", Some("acme/api"), "pr", "merged")
    );
    assert_eq!(
        (gh.reference.as_deref(), gh.title.as_str()),
        (Some("#482"), "Add retries")
    );
    assert_eq!(gh.status_label.as_deref(), Some("Merged"));
    let npm = by("2").dev.expect("npm dev");
    assert_eq!(
        (
            npm.source.as_str(),
            npm.kind.as_str(),
            npm.reference.as_deref(),
            npm.title.as_str()
        ),
        ("npm", "package", Some("2.0.1"), "@acme/ui")
    );
    let cr = by("3").dev.expect("crates dev");
    assert_eq!((cr.source.as_str(), cr.title.as_str()), ("crates", "foo"));
    assert_eq!(by("1").category.as_deref(), Some("dev"));
    assert!(by("4").dev.is_none());
    // JSON: `ref`, absent fields omitted.
    let (_, _, raw) = raw(&app, "/api/v1/list/feed").await;
    assert!(raw.contains(r##""ref":"#482""##), "{raw}");
}
