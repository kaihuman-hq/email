//! Agent API, owner UI (plan WP-C "Owner UI", security test 11 server side, state machine 2.3):
//! an agent draft opens in the composer with its banner and first-contact ticks, the server
//! refuses a send with an unticked first-contact recipient, an owner edit adopts the draft, and
//! agent drafts never pass for owner drafts in lists.

mod agent_support;
mod common;

use agent_support::*;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::agent::contract::Scope;
use email_server::db::agent_data;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, thread_state};
use email_server::web::AppState;
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

async fn web(app: &Router, req: Request<Body>, session: bool) -> (StatusCode, String) {
    let mut req = req;
    if session {
        req.headers_mut()
            .insert(header::COOKIE, common::cookie().parse().unwrap());
    }
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

fn get(u: &str) -> Request<Body> {
    Request::get(u).body(Body::empty()).unwrap()
}

fn form(u: &str, body: String) -> Request<Body> {
    Request::post(u)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body))
        .unwrap()
}

fn put(u: &str, body: serde_json::Value) -> Request<Body> {
    Request::put(u)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// The owner wrote to `known@x.example` before.
fn seed_sent(s: &AppState) {
    s.db.with_conn(|c| {
        let m = NewMessage {
            gm_msgid: 900,
            gm_thrid: 900,
            imap_uid: 900,
            message_id_header: "<m900@x>".into(),
            from_addr: "me@a.com".into(),
            to_addrs: vec!["known@x.example".into()],
            subject: "old".into(),
            body_text: "hi".into(),
            labels: vec!["\\Sent".into()],
            received_at: 1_700_000_000,
            ..Default::default()
        };
        upsert_message(c, &m, Container::Done)?;
        Ok(())
    })
    .unwrap();
}

/// An agent draft to `known` and `new` (never written to); the key.
fn agent_draft(s: &AppState, requested: bool) -> String {
    seed_sent(s);
    s.db.with_conn(|c| {
        let g = grant(&[Scope::DraftsWrite]);
        let f = json!({"to": "known@x.example, New Person <new@x.example>", "cc": "", "bcc": "",
            "subject": "Offer", "mode": "", "from": "me@a.com", "thread": ""})
        .to_string();
        let key = agent_data::insert(c, &g.id, "Hello there", &f, 100)?;
        if requested {
            agent_data::flag_send(c, &g.id, &key, 101)?;
        }
        Ok(key)
    })
    .unwrap()
}

fn send_body(key: &str, to: &str, ack: &str) -> String {
    let enc = |s: &str| s.replace(':', "%3A").replace('@', "%40").replace(' ', "+");
    format!(
        "from=me%40a.com&to={}&subject=Offer&body=Hi&agent_draft={}&ack={}",
        enc(to),
        enc(key),
        enc(ack)
    )
}

#[tokio::test]
async fn composer_shows_banner_and_marks_first_contacts_only() {
    let s = state();
    let key = agent_draft(&s, true);
    let app = common::router(s.clone());
    let (st, h) = web(&app, get(&format!("/compose?draft={key}")), true).await;
    assert_eq!(st, StatusCode::OK, "{h}");
    assert!(h.contains("Written by"), "{h}");
    assert!(h.contains("send requested"), "{h}");
    assert!(
        h.contains(&format!(r#"name="agent_draft" value="{key}""#)),
        "{h}"
    );
    assert!(h.contains("I know this recipient"), "{h}");
    assert!(
        h.contains(r#"data-agent-tick value="new@x.example""#),
        "{h}"
    );
    assert!(
        !h.contains(r#"data-agent-tick value="known@x.example""#),
        "{h}"
    );
    assert!(h.contains("Hello there") && h.contains("Offer"), "{h}");
    // A draft without a send request has no "send requested".
    let k2 = agent_draft(&s, false);
    let (_, h) = web(&app, get(&format!("/compose?draft={k2}")), true).await;
    assert!(
        h.contains("Written by") && !h.contains("send requested"),
        "{h}"
    );
    // Owner session only.
    let (st, _) = web(&app, get(&format!("/compose?draft={key}")), false).await;
    assert_ne!(st, StatusCode::OK);
}

#[tokio::test]
async fn send_needs_a_tick_for_every_first_contact_recipient() {
    let s = state();
    let key = agent_draft(&s, true);
    let app = common::router(s.clone());
    let to = "known@x.example, new@x.example";
    // No tick, a tick for someone else, and a form that claims nothing: refused, nothing queued.
    for ack in ["", "known@x.example", "other@x.example"] {
        let (st, b) = web(&app, form("/send", send_body(&key, to, ack)), true).await;
        assert!(st.is_client_error(), "{st} {b}");
        assert_eq!(outbox_count(&s), 0);
    }
    // A recipient swapped in the form is recomputed, not trusted: the tick of the old one is moot.
    let (st, _) = web(
        &app,
        form(
            "/send",
            send_body(&key, "known@x.example, evil@x.example", "new@x.example"),
        ),
        true,
    )
    .await;
    assert!(st.is_client_error());
    assert_eq!(outbox_count(&s), 0);
    // Bcc counts too.
    let b = format!(
        "{}&bcc=sneaky%40x.example",
        send_body(&key, "known@x.example", "")
    );
    let (st, _) = web(&app, form("/send", b), true).await;
    assert!(st.is_client_error());
    assert_eq!(outbox_count(&s), 0);
    // Ticked (case-insensitive): sent.
    let (st, b) = web(
        &app,
        form("/send", send_body(&key, to, "New@X.example")),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    assert_eq!(outbox_count(&s), 1);
}

#[tokio::test]
async fn only_known_recipients_need_no_tick_and_plain_sends_are_untouched() {
    let s = state();
    let key = agent_draft(&s, true);
    let app = common::router(s.clone());
    let (st, b) = web(
        &app,
        form("/send", send_body(&key, "known@x.example", "")),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    // No agent_draft field: the ordinary send path, no check.
    let (st, b) = web(
        &app,
        form(
            "/send",
            "from=me%40a.com&to=stranger%40x.example&subject=S&body=B".into(),
        ),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    assert_eq!(outbox_count(&s), 2);
}

#[tokio::test]
async fn owner_edit_adopts_the_draft() {
    let s = state();
    let key = agent_draft(&s, true);
    let app = common::router(s.clone());
    let (_, lst) = web(&app, get("/drafts"), true).await;
    let v: serde_json::Value = serde_json::from_str(&lst).unwrap();
    assert_eq!(v[0]["origin"], "agent");
    assert!(v[0]["client"].is_string() && v[0]["key"] == key.as_str());
    assert_eq!(
        s.db.with_conn(|c| thread_state::parked_counts(c, 0))
            .unwrap()
            .agent_drafts,
        1
    );
    let (st, _) = web(
        &app,
        put(
            &format!("/drafts/{key}"),
            json!({"body": "edited", "fields": {"to": "known@x.example", "subject": "Offer"}, "updated_at": 4_000_000_000_000i64}),
        ),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let row: (String, Option<i64>) =
        s.db.with_conn(|c| {
            Ok(c.query_row(
                "SELECT origin, send_requested_at FROM drafts WHERE key = ?1",
                [&key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        })
        .unwrap();
    assert_eq!(row, (String::new(), None));
    let (_, lst) = web(&app, get("/drafts"), true).await;
    let v: serde_json::Value = serde_json::from_str(&lst).unwrap();
    assert_eq!(v[0]["origin"], "local");
    assert_eq!(
        s.db.with_conn(|c| thread_state::parked_counts(c, 0))
            .unwrap()
            .agent_drafts,
        0
    );
    // Opened again: an ordinary draft, no banner.
    let (_, h) = web(&app, get(&format!("/compose?draft={key}")), true).await;
    assert!(!h.contains("Written by"), "{h}");
}

#[tokio::test]
async fn lists_mark_agent_drafts_and_the_sidebar_entry_needs_one() {
    let s = state();
    let app = common::router(s.clone());
    let (_, side) = web(&app, get("/sidebar"), true).await;
    assert!(!side.contains("Agent drafts"), "{side}");
    let key = agent_draft(&s, false);
    let (st, side) = web(&app, get("/sidebar"), true).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        side.contains("Agent drafts") && side.contains("/agent-drafts"),
        "{side}"
    );
    let (st, page) = web(&app, get("/agent-drafts"), true).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        page.contains("Agent draft ·") && page.contains(&format!("/compose?draft={key}")),
        "{page}"
    );
    // Never merged into the plain `new` slot.
    assert_eq!(
        s.db.with_conn(|c| Ok(c.query_row(
            "SELECT COUNT(*) FROM drafts WHERE key = 'new'",
            [],
            |r| r.get::<_, i64>(0)
        )?))
        .unwrap(),
        0
    );
}

#[tokio::test]
async fn request_send_rings_the_bell() {
    let s = state();
    let g = grant(&agent_support::ALL);
    let a = app(&s, Some(g));
    let key = save(&a, "idem-0001", "x@y.zz", "Hello").await;
    let n = |s: &AppState| count(s, "SELECT COUNT(*) FROM push_notes");
    assert_eq!(n(&s), 0);
    let (_, v) = call(
        &a,
        "request_send",
        json!({"draft": key, "idem": "idem-0002"}),
    )
    .await;
    assert!(!result(&v).1, "{v}");
    assert_eq!(n(&s), 1);
    // A repeated request is "held" already: no second note.
    let _ = call(
        &a,
        "request_send",
        json!({"draft": key, "idem": "idem-0003"}),
    )
    .await;
    assert_eq!(n(&s), 1);
}

/// An agent reply draft sends what the owner saw: no quote of the thread's latest message
/// (it may be mail withheld from the agent) unless the owner's form asks for one.
#[tokio::test]
async fn agent_reply_draft_sends_no_hidden_quote() {
    let s = state();
    seed_sent(&s);
    s.db.with_conn(|c| {
        let m = NewMessage {
            gm_msgid: 901,
            gm_thrid: 901,
            imap_uid: 901,
            message_id_header: "<m901@x>".into(),
            from_addr: "noreply@accounts.example".into(),
            to_addrs: vec!["me@a.com".into()],
            subject: "Your sign-in code".into(),
            body_text: "Your code is 482913".into(),
            labels: vec!["\\Inbox".into()],
            received_at: 1_700_000_100,
            ..Default::default()
        };
        upsert_message(c, &m, Container::NeedsAnswer)?;
        Ok(())
    })
    .unwrap();
    let key =
        s.db.with_conn(|c| {
            let g = grant(&[Scope::DraftsWrite]);
            let f = json!({"to": "known@x.example", "cc": "", "bcc": "", "subject": "Re: call",
                "mode": "reply", "from": "me@a.com", "thread": "901"})
            .to_string();
            agent_data::insert(c, &g.id, "Notes, thanks", &f, 100)
        })
        .unwrap();
    let app = common::router(s.clone());
    let (st, page) = web(&app, get(&format!("/compose?draft={key}")), true).await;
    assert_eq!(st, StatusCode::OK);
    assert!(!page.contains("482913"), "composer shows no hidden text");
    let b = format!("{}&thread=901", send_body(&key, "known@x.example", ""));
    let (st, b) = web(&app, form("/send", b), true).await;
    assert_eq!(st, StatusCode::OK, "{b}");
    let leaked =
        s.db.with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM outbox WHERE payload_json LIKE '%482913%'",
                [],
                |r| r.get::<_, i64>(0),
            )?)
        })
        .unwrap_or(-1);
    assert_eq!(leaked, 0, "quote of the latest message went out");
}
