//! `GET /threads/{id}?prefetch=1` does not mark read; slots are inlined.

mod common;
use common::{cookie, router};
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

const ICS: &str = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:u1\r\n\
DTSTART:20261215T100000Z\r\nDTEND:20261215T110000Z\r\nORGANIZER;CN=Alice:mailto:alice@x.example\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:me@a.com\r\nSEQUENCE:0\r\nSUMMARY:Planning\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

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

fn put(st: &AppState, thr: i64, ics: bool, unsub: bool) {
    st.db
        .with_conn(|c| {
            let m = NewMessage {
                gm_msgid: thr,
                gm_thrid: thr,
                imap_uid: thr as u32,
                message_id_header: format!("<m{thr}@x.example>"),
                from_addr: "alice@x.example".into(),
                from_name: "Alice".into(),
                to_addrs: vec!["me@a.com".into()],
                subject: "Planning".into(),
                body_text: "hello".into(),
                has_ics: ics,
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000,
                headers: if unsub {
                    [(
                        "list-unsubscribe".to_string(),
                        "<mailto:u@list.example>".to_string(),
                    )]
                    .into()
                } else {
                    Default::default()
                },
                ..Default::default()
            };
            upsert_message(c, &m, Container::NeedsAnswer)?;
            if ics {
                email_server::ics::store(c, thr, ICS)?;
            }
            Ok(())
        })
        .unwrap();
}

fn unread(st: &AppState, thr: i64) -> i64 {
    st.db
        .with_conn(|c| {
            Ok(email_server::db::threads::get_thread(c, thr)?
                .unwrap()
                .unread_count)
        })
        .unwrap()
}

async fn hx(app: &Router, uri: &str) -> (StatusCode, String) {
    let res = app
        .clone()
        .oneshot(
            Request::get(uri)
                .header(header::COOKIE, cookie())
                .header("hx-request", "true")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

#[tokio::test]
async fn prefetch_keeps_unread_and_normal_get_marks_read() {
    let st = state();
    put(&st, 5, false, false);
    let app = router(st.clone());
    assert!(unread(&st, 5) > 0);
    let (s, html) = hx(&app, "/threads/5?prefetch=1").await;
    assert_eq!(s, StatusCode::OK);
    assert!(html.contains("data-thrid"), "{html}");
    assert!(unread(&st, 5) > 0);
    let (s, _) = hx(&app, "/threads/5").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(unread(&st, 5), 0);
}

#[tokio::test]
async fn slots_are_inlined() {
    let st = state();
    put(&st, 6, true, true);
    let app = router(st.clone());
    let (_, html) = hx(&app, "/threads/6?prefetch=1").await;
    for c in [
        "class=\"invites\"",
        "class=\"state-slot\"",
        "class=\"unsub-slot\"",
    ] {
        assert!(html.contains(c), "{c}: {html}");
    }
    for g in ["/invites\"", "/state\"", "/unsubscribe\""] {
        assert!(!html.contains(&format!("hx-get=\"/threads/6{g}")), "{g}");
    }
    assert!(!html.contains("<!--slot:"), "{html}");
    assert_eq!(html.matches("hx-trigger=\"load\"").count(), 1, "{html}");
    assert!(html.contains("data-unsub=\"6\""), "{html}");
    assert!(html.contains("Planning") && html.contains("rsvp"), "{html}");
    let (_, chips) = hx(&app, "/threads/6/state").await;
    assert!(html.contains(chips.trim()), "{chips}\n{html}");
}
