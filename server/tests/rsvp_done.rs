//! An RSVP answer moves the invite's thread to Done (`workflow::rsvp_done`): list rows, the
//! reader card, the calendar route; `remove` never moves; the undo move writes no rule.

mod common;
use common::{cookie, cookie_for, gcal, router};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, get_thread, upsert_message};
use email_server::db::{Container, Db};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn ics(method: &str, uid: &str, attendee: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nMETHOD:{method}\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
DTSTART:20261215T100000Z\r\nDTEND:20261215T110000Z\r\nORGANIZER;CN=Alice:mailto:alice@x.example\r\n\
{attendee}\r\nSEQUENCE:0\r\nSUMMARY:Planning\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

const ME: &str = "ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:me@a.com";
const GME: &str = "ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:me@gmail.com";

fn put(st: &AppState, thr: i64, msgid: i64, ics_text: &str, c: Container) {
    st.db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: msgid,
                gm_thrid: thr,
                imap_uid: msgid as u32,
                message_id_header: format!("<m{msgid}@x.example>"),
                from_addr: "alice@x.example".into(),
                from_name: "Alice".into(),
                to_addrs: vec!["me@a.com".into()],
                subject: format!("Thread {thr}"),
                has_ics: true,
                received_at: 1000,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            email_server::ics::store(conn, msgid, ics_text)?;
            Ok(())
        })
        .unwrap();
}

fn state() -> AppState {
    let cfg = Arc::new(
        Config::from_toml_str(
            r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
[providers.cf]
type = "cloudflare"
account_id = "a"
api_token_env = "X"
[[identities]]
email = "me@a.com"
name = "Me"
provider = "cf"
default = true
"#,
        )
        .unwrap(),
    );
    let (ui_tx, _) = broadcast::channel(16);
    let (imap_tx, _rx) = mpsc::channel(16);
    AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    }
}

struct Res {
    status: StatusCode,
    body: String,
    trigger: Option<String>,
}

async fn call(app: &Router, ck: &str, uri: &str, form: &str) -> Res {
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header(header::COOKIE, ck)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(form.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = res.status();
    let trigger = res
        .headers()
        .get("hx-trigger")
        .map(|v| v.to_str().unwrap().to_string());
    let body = res.into_body().collect().await.unwrap().to_bytes();
    Res {
        status,
        body: String::from_utf8_lossy(&body).into_owned(),
        trigger,
    }
}

fn container(st: &AppState, thr: i64) -> String {
    st.db
        .with_conn(|c| Ok(get_thread(c, thr)?.unwrap().container))
        .unwrap()
}

fn count(st: &AppState, sql: &str) -> i64 {
    st.db
        .with_conn(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
        .unwrap()
}

#[tokio::test]
async fn outbox_answer_moves_to_done_and_undo_writes_no_rule() {
    let st = state();
    put(
        &st,
        1,
        11,
        &ics("REQUEST", "a@x", ME),
        Container::NeedsAnswer,
    );
    let app = router(st.clone());
    let ck = cookie();
    let r = call(&app, &ck, "/threads/1/rsvp", "answer=accepted").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let v: Value = serde_json::from_str(&r.body).unwrap();
    assert_eq!(v["via"], "outbox");
    assert_eq!(v["moved"], json!({"from": "needs-answer", "to": "done"}));
    assert_eq!(container(&st, 1), "done");
    assert!(
        count(&st, "SELECT COUNT(*) FROM imap_queue") > 0,
        "Gmail mirror queued"
    );
    let rules = "SELECT (SELECT COUNT(*) FROM sender_rules) + (SELECT COUNT(*) FROM smart_rules)";
    assert_eq!(count(&st, rules), 0, "the RSVP move saves no rule");

    // Already Done: answered again, nothing moves.
    let r = call(&app, &ck, "/threads/1/rsvp", "answer=declined").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let v: Value = serde_json::from_str(&r.body).unwrap();
    assert_eq!(v["moved"], Value::Null);
    assert!(v.as_object().unwrap().contains_key("moved"));

    // Undo of the move (the client's request): back, no rule, the answer stays.
    let r = call(
        &app,
        &ck,
        "/threads/1/container",
        "container=needs-answer&always=0",
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(container(&st, 1), "needs-answer");
    assert_eq!(count(&st, rules), 0, "always=0 writes no rule");
    assert_eq!(
        count(
            &st,
            "SELECT COUNT(*) FROM message_ics WHERE rsvp = 'declined'"
        ),
        1
    );
}

#[tokio::test]
async fn reader_card_moves_and_triggers_rsvp_moved() {
    let st = state();
    put(&st, 3, 31, &ics("REQUEST", "c@x", ME), Container::Feed);
    let app = router(st.clone());
    let r = call(&app, &cookie(), "/invites/31/rsvp", "answer=tentative").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(container(&st, 3), "done");
    let t: Value = serde_json::from_str(r.trigger.as_deref().expect("HX-Trigger")).unwrap();
    assert_eq!(
        t,
        json!({"rsvp-moved": {"thrid": "3", "from": "feed", "answer": "tentative"}})
    );
    // Already Done: no trigger.
    let r = call(&app, &cookie(), "/invites/31/rsvp", "answer=accepted").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.trigger, None);
}

fn cal_event() -> Value {
    json!({
        "id": "b2", "etag": "\"e-b2\"", "status": "confirmed", "summary": "Planning",
        "iCalUID": "inv-1@x.example",
        "start": {"dateTime": "2026-12-15T10:00:00+01:00", "timeZone": "Europe/Berlin"},
        "end": {"dateTime": "2026-12-15T11:00:00+01:00", "timeZone": "Europe/Berlin"},
        "organizer": {"email": "alice@x.example"},
        "attendees": [{"email": "alice@x.example", "organizer": true, "responseStatus": "accepted"},
            {"email": "me@gmail.com", "self": true, "responseStatus": "needsAction"}]
    })
}

#[tokio::test]
async fn calendar_path_moves_and_remove_never_moves() {
    let (base, m) = gcal::mock().await;
    m.events.lock().unwrap().push(cal_event());
    let (app, st) = gcal::app(&base);
    gcal::connect(&st);
    let ck = cookie_for("https://mail.test");
    put(
        &st,
        1,
        11,
        &ics("REQUEST", "inv-1@x.example", GME),
        Container::NeedsAnswer,
    );
    put(
        &st,
        2,
        21,
        &ics("CANCEL", "inv-1@x.example", GME),
        Container::NeedsAnswer,
    );
    let r = gcal::send(&app, "GET", &gcal::events_uri(), &ck, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = call(&app, &ck, "/threads/1/rsvp", "answer=declined").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let v: Value = serde_json::from_str(&r.body).unwrap();
    assert_eq!(v["via"], "calendar");
    assert_eq!(v["moved"], json!({"from": "needs-answer", "to": "done"}));
    assert_eq!(container(&st, 1), "done");

    let r = call(&app, &ck, "/threads/2/rsvp", "answer=remove").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let v: Value = serde_json::from_str(&r.body).unwrap();
    assert_eq!(v["moved"], Value::Null);
    assert_eq!(container(&st, 2), "needs-answer", "remove never moves");
}

#[tokio::test]
async fn calendar_route_moves_the_thread_of_the_events_invite() {
    let (base, m) = gcal::mock().await;
    m.events.lock().unwrap().push(cal_event());
    let (app, st) = gcal::app(&base);
    gcal::connect(&st);
    let ck = cookie_for("https://mail.test");
    put(
        &st,
        1,
        11,
        &ics("REQUEST", "inv-1@x.example", GME),
        Container::NeedsAnswer,
    );
    gcal::send(&app, "GET", &gcal::events_uri(), &ck, None).await;
    let r = gcal::send(
        &app,
        "POST",
        "/calendar/events/b2/rsvp",
        &ck,
        Some(json!({"answer": "accepted"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["my_status"], "accepted");
    assert_eq!(
        r.json["moved"],
        json!({"from": "needs-answer", "to": "done", "thrid": "1"})
    );
    assert_eq!(container(&st, 1), "done");
}

async fn delete(app: &Router, ck: &str, uri: &str) -> StatusCode {
    app.clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(uri)
                .header(header::COOKIE, ck)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

/// Cancelling the queued RSVP mail (outbox undo, web `DELETE /outbox/{id}`) moves the thread
/// back like the Undo of the move; a later move by hand is kept.
#[tokio::test]
async fn cancelling_the_rsvp_mail_moves_the_thread_back() {
    let st = state();
    put(&st, 5, 51, &ics("REQUEST", "e@x", ME), Container::Feed);
    put(
        &st,
        6,
        61,
        &ics("REQUEST", "f@x", ME),
        Container::NeedsAnswer,
    );
    let app = router(st.clone());
    let ck = cookie();
    let r = call(&app, &ck, "/threads/5/rsvp", "answer=accepted").await;
    let v: Value = serde_json::from_str(&r.body).unwrap();
    let id = v["outbox_id"].as_str().unwrap().to_string();
    assert_eq!(container(&st, 5), "done");
    assert_eq!(
        delete(&app, &ck, &format!("/outbox/{id}")).await,
        StatusCode::OK
    );
    assert_eq!(container(&st, 5), "feed", "cancel puts it back");

    // Reader card path; moved again by hand before the cancel: stays where the user put it.
    let r = call(&app, &ck, "/invites/61/rsvp", "answer=declined").await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(container(&st, 6), "done");
    let id: String = st
        .db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT id FROM outbox WHERE status = 'queued' ORDER BY rowid DESC LIMIT 1",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    call(
        &app,
        &ck,
        "/threads/6/container",
        "container=waiting&always=0",
    )
    .await;
    assert_eq!(
        delete(&app, &ck, &format!("/outbox/{id}")).await,
        StatusCode::OK
    );
    assert_eq!(container(&st, 6), "waiting");
}
