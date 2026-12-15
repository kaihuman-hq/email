//! Calendar invites in list rows: chip HTML in one batch, newest-message rule, the
//! `POST /threads/{id}/rsvp` route via the outbox and via Google Calendar.

mod common;
use common::{cookie, cookie_for, gcal, router};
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
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn ics(method: &str, uid: &str, seq: i64, attendee: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nMETHOD:{method}\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
DTSTART:20261215T100000Z\r\nDTEND:20261215T110000Z\r\nORGANIZER;CN=Alice:mailto:alice@x.example\r\n\
{attendee}\r\nSEQUENCE:{seq}\r\nSUMMARY:Planning\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

const ME: &str = "ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:me@a.com";

fn put(st: &AppState, thr: i64, msgid: i64, at: i64, ics_text: Option<&str>) {
    st.db
        .with_conn(|c| {
            let m = NewMessage {
                gm_msgid: msgid,
                gm_thrid: thr,
                imap_uid: msgid as u32,
                message_id_header: format!("<m{msgid}@x.example>"),
                from_addr: "alice@x.example".into(),
                from_name: "Alice".into(),
                to_addrs: vec!["me@a.com".into()],
                subject: format!("Thread {thr}"),
                has_ics: ics_text.is_some(),
                received_at: at,
                ..Default::default()
            };
            upsert_message(c, &m, Container::NeedsAnswer)?;
            if let Some(t) = ics_text {
                email_server::ics::store(c, msgid, t)?;
            }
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

async fn call(
    app: &Router,
    ck: &str,
    method: &str,
    uri: &str,
    form: Option<&str>,
) -> (StatusCode, String) {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, ck);
    if form.is_some() {
        b = b.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    }
    let res = app
        .clone()
        .oneshot(
            b.body(Body::from(form.unwrap_or_default().to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn chips_in_one_list_and_only_for_the_newest_message() {
    let st = state();
    put(&st, 1, 11, 1000, Some(&ics("REQUEST", "a@x", 0, ME)));
    put(&st, 2, 21, 1000, Some(&ics("REQUEST", "b@x", 2, ME)));
    put(&st, 3, 31, 1000, Some(&ics("CANCEL", "c@x", 1, ME)));
    // Invite first, a plain answer after it: the row carries no chip.
    put(&st, 4, 41, 1000, Some(&ics("REQUEST", "d@x", 0, ME)));
    put(&st, 4, 42, 2000, None);
    let app = router(st);
    let (s, html) = call(&app, &cookie(), "GET", "/containers/needs-answer", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(html.matches("chip-invite").count(), 3, "{html}");
    for k in ["invite", "update", "cancelled"] {
        assert!(html.contains(&format!(r#"data-kind="{k}""#)), "{k}");
    }
    assert!(html.contains("Tue 15 Dec 10:00"), "{html}");
    // Answer buttons for the two requests only, outside .meta.
    assert_eq!(html.matches("class=\"set-cal\"").count(), 2, "{html}");
    assert_eq!(html.matches("data-answer=\"accepted\"").count(), 2);
}

#[tokio::test]
async fn route_by_outbox_queues_a_reply_and_marks_the_row() {
    let st = state();
    put(&st, 1, 11, 1000, Some(&ics("REQUEST", "a@x", 0, ME)));
    let app = router(st.clone());
    let ck = cookie();
    let (s, _) = call(&app, &ck, "POST", "/threads/1/rsvp", Some("answer=bogus")).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(&app, &ck, "POST", "/threads/1/rsvp", Some("answer=remove")).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "remove needs the calendar");
    let (s, _) = call(
        &app,
        &ck,
        "POST",
        "/threads/9/rsvp",
        Some("answer=accepted"),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, body) = call(
        &app,
        &ck,
        "POST",
        "/threads/1/rsvp",
        Some("answer=tentative"),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        (v["via"].as_str(), v["label"].as_str()),
        (Some("outbox"), Some("Maybe"))
    );
    assert!(v["outbox_id"].is_string());
    let n: i64 = st
        .db
        .with_conn(|c| Ok(c.query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(n, 1);
    // The answer moved the thread to Done (`workflow::rsvp_done`).
    let (_, html) = call(&app, &ck, "GET", "/containers/done", None).await;
    assert!(
        html.contains(r#"data-rsvp="tentative""#) && html.contains("Maybe"),
        "{html}"
    );
    assert!(html.contains(r#"data-answer="tentative" title="Maybe (Shift T)" aria-label="Answer maybe" aria-pressed="true""#), "{html}");
}

#[tokio::test]
async fn route_by_calendar_when_the_event_is_cached() {
    let (base, m) = gcal::mock().await;
    m.events.lock().unwrap().push(json!({
        "id": "b2", "etag": "\"e-b2\"", "status": "confirmed", "summary": "Planning",
        "iCalUID": "inv-1@x.example",
        "start": {"dateTime": "2026-12-15T10:00:00+01:00", "timeZone": "Europe/Berlin"},
        "end": {"dateTime": "2026-12-15T11:00:00+01:00", "timeZone": "Europe/Berlin"},
        "organizer": {"email": "alice@x.example"},
        "attendees": [{"email": "alice@x.example", "organizer": true, "responseStatus": "accepted"},
            {"email": "me@gmail.com", "self": true, "responseStatus": "needsAction"}]
    }));
    let (app, st) = gcal::app(&base);
    gcal::connect(&st);
    let ck = cookie_for("https://mail.test");
    let attendee = "ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:me@gmail.com";
    put(
        &st,
        1,
        11,
        1000,
        Some(&ics("REQUEST", "inv-1@x.example", 0, attendee)),
    );
    // No cached event yet: no calendar id on the row, answer goes by mail.
    let (_, html) = call(&app, &ck, "GET", "/containers/needs-answer", None).await;
    assert!(
        html.contains("chip-invite") && !html.contains("data-cal-id"),
        "{html}"
    );
    let r = gcal::send(&app, "GET", &gcal::events_uri(), &ck, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let (_, html) = call(&app, &ck, "GET", "/containers/needs-answer", None).await;
    assert!(html.contains(r#"data-cal-id="b2""#), "{html}");
    let (s, body) = call(
        &app,
        &ck,
        "POST",
        "/threads/1/rsvp",
        Some("answer=declined"),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        (v["via"].as_str(), v["label"].as_str()),
        (Some("calendar"), Some("Not going"))
    );
    let sent: Value = serde_json::from_str(&m.last("PATCH").body).unwrap();
    assert_eq!(sent["attendees"][1]["responseStatus"], "declined");
    let n: i64 = st
        .db
        .with_conn(|c| Ok(c.query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(n, 0, "no mail on the calendar path");
    let (_, html) = call(&app, &ck, "GET", "/containers/done", None).await;
    assert!(
        html.contains(r#"data-rsvp="declined""#) && html.contains("Not going"),
        "{html}"
    );
    // A cancelled thread: remove deletes the event.
    put(
        &st,
        2,
        21,
        2000,
        Some(&ics("CANCEL", "inv-1@x.example", 1, attendee)),
    );
    let (s, body) = call(&app, &ck, "POST", "/threads/2/rsvp", Some("answer=remove")).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(m.last("DELETE").path.rsplit('/').next(), Some("b2"));
}

#[test]
fn path_decision() {
    use email_server::web::ai_routes::{RsvpPath, pick_rsvp_path};
    assert_eq!(
        pick_rsvp_path(true, Some("e".into())),
        RsvpPath::Calendar("e".into())
    );
    assert_eq!(pick_rsvp_path(false, Some("e".into())), RsvpPath::Outbox);
    assert_eq!(pick_rsvp_path(true, None), RsvpPath::Outbox);
}
