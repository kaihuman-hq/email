//! Mobile v2 thread doc additions, RSVP and agenda (`/api/v1`, WP-S3).

mod common;
use common::{gcal, router};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, get_thread, upsert_message};
use email_server::db::{Container, Db, thread_state};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::web::api::model::{Agenda, RsvpOut, ThreadDoc};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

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
"#,
        )
        .unwrap(),
    );
    let (ui_tx, _) = broadcast::channel(16);
    let (imap_tx, imap_rx) = mpsc::channel(64);
    std::mem::forget(imap_rx);
    AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    }
}

fn ics(method: &str, uid: &str, attendee: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nMETHOD:{method}\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
DTSTART:20261215T100000Z\r\nDTEND:20261215T110000Z\r\nORGANIZER;CN=Alice:mailto:alice@x.example\r\n\
{attendee}\r\nSEQUENCE:0\r\nSUMMARY:Planning\r\nLOCATION:Room 1\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

const ME: &str = "ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:me@a.com";
const GME: &str = "ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:me@gmail.com";
/// 2026-12-15 10:00 / 11:00 UTC.
const START: i64 = 1_797_328_800;

struct Msg<'a> {
    thr: i64,
    id: i64,
    c: Container,
    labels: &'a [&'a str],
    unsub: bool,
    ics: Option<String>,
}

fn put(st: &AppState, m: Msg<'_>) {
    st.db
        .with_conn(|conn| {
            let mut headers = email_server::workflow::Headers::new();
            if m.unsub {
                headers.insert(
                    "list-unsubscribe".into(),
                    "<https://news.example/u/1>".into(),
                );
                headers.insert(
                    "list-unsubscribe-post".into(),
                    "List-Unsubscribe=One-Click".into(),
                );
            }
            let n = NewMessage {
                gm_msgid: m.id,
                gm_thrid: m.thr,
                imap_uid: m.id as u32,
                message_id_header: format!("<m{}@x.example>", m.id),
                from_addr: "alice@x.example".into(),
                from_name: "Alice".into(),
                to_addrs: vec!["me@a.com".into()],
                subject: format!("Thread {}", m.thr),
                labels: m.labels.iter().map(|l| l.to_string()).collect(),
                has_ics: m.ics.is_some(),
                headers,
                received_at: 1000 + m.id,
                ..Default::default()
            };
            upsert_message(conn, &n, m.c)?;
            if let Some(t) = &m.ics {
                email_server::ics::store(conn, m.id, t)?;
            }
            Ok(())
        })
        .unwrap();
}

async fn call(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, String) {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, common::bearer());
    if body.is_some() {
        b = b.header(header::CONTENT_TYPE, "application/json");
    }
    let req = b
        .body(match body {
            Some(v) => Body::from(v.to_string()),
            None => Body::empty(),
        })
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned())
}

async fn doc(app: &Router, id: i64) -> (ThreadDoc, Value) {
    let (st, b) = call(app, "GET", &format!("/api/v1/threads/{id}"), None).await;
    assert_eq!(st, StatusCode::OK, "{b}");
    (
        serde_json::from_str(&b).unwrap_or_else(|e| panic!("{e}: {b}")),
        serde_json::from_str(&b).unwrap(),
    )
}

fn container(st: &AppState, thr: i64) -> String {
    st.db
        .with_conn(|c| Ok(get_thread(c, thr)?.unwrap().container))
        .unwrap()
}

#[tokio::test]
async fn thread_doc_carries_unsub_projects_remind_and_delete_date() {
    let st = state();
    put(
        &st,
        Msg {
            thr: 1,
            id: 11,
            c: Container::Feed,
            labels: &["Projects/Acme", "Delete/2026-12-24", "To be deleted"],
            unsub: true,
            ics: None,
        },
    );
    put(
        &st,
        Msg {
            thr: 2,
            id: 21,
            c: Container::Feed,
            labels: &[],
            unsub: false,
            ics: None,
        },
    );
    st.db
        .with_conn(|c| {
            thread_state::set_reminder(c, 1, 2_000_000_000, 1)?;
            Ok(())
        })
        .unwrap();
    let app = router(st.clone());
    let (d, v) = doc(&app, 1).await;
    assert!(d.unsub);
    assert_eq!(d.thread.projects, ["Acme"]);
    assert_eq!(d.thread.state.remind_at, Some(2_000_000_000));
    assert_eq!(d.thread.state.delete_on.as_deref(), Some("2026-12-24"));
    assert!(d.invite.is_none() && v.get("invite").is_none());

    // Plain thread: v1 shape plus `unsub: false`, nothing else.
    let (d, v) = doc(&app, 2).await;
    assert!(!d.unsub);
    assert_eq!(v["unsub"], false);
    assert!(v["thread"].get("projects").is_none(), "{v}");
    assert!(v["thread"]["state"].get("remind_at").is_none());
    assert!(v["thread"]["state"].get("delete_on").is_none());
}

#[tokio::test]
async fn thread_doc_invite_and_rsvp_by_mail_moves_to_done() {
    let st = state();
    put(
        &st,
        Msg {
            thr: 1,
            id: 11,
            c: Container::NeedsAnswer,
            labels: &[],
            unsub: false,
            ics: Some(ics("REQUEST", "a@x", ME)),
        },
    );
    put(
        &st,
        Msg {
            thr: 2,
            id: 21,
            c: Container::Feed,
            labels: &[],
            unsub: false,
            ics: Some(ics("CANCEL", "b@x", ME)),
        },
    );
    let app = router(st.clone());
    let (d, _) = doc(&app, 1).await;
    let i = d.invite.expect("invite");
    assert_eq!(
        (i.title.as_str(), i.start, i.end, i.all_day),
        ("Planning", START, START + 3600, false)
    );
    assert_eq!(i.r#where.as_deref(), Some("Room 1"));
    assert!(i.can_answer && !i.cancelled && i.answer.is_none());

    let (d, _) = doc(&app, 2).await;
    let i = d.invite.expect("cancelled invite");
    assert!(i.cancelled && !i.can_answer);

    // Bad answer.
    let (code, b) = call(
        &app,
        "POST",
        "/api/v1/threads/1/rsvp",
        Some(json!({"answer":"accepted"})),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{b}");
    assert!(b.contains(r#""code":"bad_answer""#), "{b}");

    let (code, b) = call(
        &app,
        "POST",
        "/api/v1/threads/1/rsvp",
        Some(json!({"answer":"yes"})),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{b}");
    let r: RsvpOut = serde_json::from_str(&b).unwrap();
    assert_eq!((r.answer.as_str(), r.via.as_str()), ("yes", "mail"));
    let m = r.moved.expect("moved");
    assert_eq!((m.from, m.to), (Container::NeedsAnswer, Container::Done));
    assert_eq!(container(&st, 1), "done");
    let (d, _) = doc(&app, 1).await;
    assert_eq!(d.invite.unwrap().answer.as_deref(), Some("yes"));

    // Already Done: answered again, nothing moves (`moved: null` present).
    let (code, b) = call(
        &app,
        "POST",
        "/api/v1/threads/1/rsvp",
        Some(json!({"answer":"no"})),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{b}");
    let v: Value = serde_json::from_str(&b).unwrap();
    assert_eq!(v["moved"], Value::Null);
    assert_eq!(v["answer"], "no");

    // No invite in the thread.
    put(
        &st,
        Msg {
            thr: 3,
            id: 31,
            c: Container::Feed,
            labels: &[],
            unsub: false,
            ics: None,
        },
    );
    let (code, _) = call(
        &app,
        "POST",
        "/api/v1/threads/3/rsvp",
        Some(json!({"answer":"yes"})),
    )
    .await;
    assert_eq!(code, StatusCode::NOT_FOUND);
}

fn rfc(ts: i64) -> String {
    let s = email_server::calendar::rfc3339_utc(ts);
    // `2026-12-15T10:00:00Z` -> `+00:00` like Google's answers.
    s.trim_end_matches('Z').to_string() + "+00:00"
}

#[tokio::test]
async fn rsvp_through_the_calendar_and_agenda_when_connected() {
    let (base, m) = gcal::mock().await;
    let now = email_server::db::now_unix();
    let soon = now - now.rem_euclid(3600) + 2 * 86_400;
    m.events.lock().unwrap().extend([
        json!({
            "id": "b2", "etag": "\"e-b2\"", "status": "confirmed", "summary": "Planning",
            "iCalUID": "inv-1@x.example", "location": "Room 1",
            "start": {"dateTime": rfc(soon), "timeZone": "UTC"},
            "end": {"dateTime": rfc(soon + 3600), "timeZone": "UTC"},
            "organizer": {"email": "alice@x.example"},
            "attendees": [{"email": "alice@x.example", "organizer": true, "responseStatus": "accepted"},
                {"email": "me@gmail.com", "self": true, "responseStatus": "tentative"}]
        }),
        gcal::ev("far", "Too far", &rfc(now + 40 * 86_400), &rfc(now + 40 * 86_400 + 60)),
    ]);
    let (app, st) = gcal::app(&base);
    gcal::connect(&st);
    put(
        &st,
        Msg {
            thr: 1,
            id: 11,
            c: Container::NeedsAnswer,
            labels: &[],
            unsub: false,
            ics: Some(ics("REQUEST", "inv-1@x.example", GME)),
        },
    );

    let (code, b) = call(&app, "GET", "/api/v1/agenda?tzo=-60&days=14", None).await;
    assert_eq!(code, StatusCode::OK, "{b}");
    let a: Agenda = serde_json::from_str(&b).unwrap();
    assert!(a.connected);
    assert_eq!(a.items.len(), 1, "{b}");
    let e = &a.items[0];
    assert_eq!(
        (e.id.as_str(), e.title.as_str(), e.start, e.end, e.all_day),
        ("b2", "Planning", soon, soon + 3600, false)
    );
    assert_eq!(e.r#where.as_deref(), Some("Room 1"));
    assert_eq!(e.answer.as_deref(), Some("maybe"));
    for bad in ["days=0", "days=32", "days=x"] {
        let (code, _) = call(&app, "GET", &format!("/api/v1/agenda?{bad}"), None).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{bad}");
    }

    // The invite's event is cached now: its times come from the calendar.
    let (d, _) = doc(&app, 1).await;
    let i = d.invite.unwrap();
    assert_eq!((i.start, i.end), (soon, soon + 3600));

    let (code, b) = call(
        &app,
        "POST",
        "/api/v1/threads/1/rsvp",
        Some(json!({"answer":"no"})),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{b}");
    let r: RsvpOut = serde_json::from_str(&b).unwrap();
    assert_eq!((r.answer.as_str(), r.via.as_str()), ("no", "calendar"));
    assert!(r.moved.is_some());
    assert_eq!(container(&st, 1), "done");
}

#[tokio::test]
async fn agenda_not_connected_is_empty() {
    let (base, _m) = gcal::mock().await;
    let (app, _st) = gcal::app(&base);
    let (code, b) = call(&app, "GET", "/api/v1/agenda", None).await;
    assert_eq!(code, StatusCode::OK, "{b}");
    let a: Agenda = serde_json::from_str(&b).unwrap();
    assert!(!a.connected && a.items.is_empty());
}

#[tokio::test]
async fn new_routes_need_a_device_token() {
    let st = state();
    let app = router(st.clone());
    common::api_guard(
        &app,
        &st,
        &[
            ("POST", "/api/v1/threads/1/rsvp"),
            ("GET", "/api/v1/agenda?tzo=0&days=14"),
        ],
    )
    .await;
}
