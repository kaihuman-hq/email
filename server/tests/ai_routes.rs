//! Phase 3 routes: AI fragments, `.ics` RSVP, agenda. In-memory DB and local
//! mock servers for the LLM and kaihuman.

mod common;
use common::{cookie, router};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::{Json, Router};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db};
use email_server::sender::{OutgoingEmail, SenderRegistry};
use email_server::web::AppState;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

// `PATH` is always set: it doubles as token / API key env var without `set_var`.
const ICS: &str = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:ev1@x.com\r\n\
DTSTART:20261215T100000Z\r\nDTEND:20261215T110000Z\r\nORGANIZER;CN=Alice:mailto:alice@x.com\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:me@b.com\r\nSUMMARY:Planning\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

fn state(extra: &str) -> AppState {
    let toml = format!(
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
[[identities]]
email = "me@b.com"
name = "Me B"
provider = "cf"
{extra}
"#
    );
    let cfg = Arc::new(Config::from_toml_str(&toml).unwrap());
    let (ui_tx, _) = broadcast::channel(16);
    let (imap_tx, _rx) = mpsc::channel(16);
    let st = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    st.db
        .with_conn(|c| {
            let m = NewMessage {
                gm_msgid: 1,
                gm_thrid: 100,
                imap_uid: 7,
                message_id_header: "<m1@x.com>".into(),
                from_addr: "alice@x.com".into(),
                from_name: "Alice".into(),
                to_addrs: vec!["me@b.com".into()],
                subject: "Invoice pineapple".into(),
                body_text: "please pay the pineapple invoice by Dec 15".into(),
                has_ics: true,
                received_at: 1_700_000_000,
                ..Default::default()
            };
            upsert_message(c, &m, Container::Screener)?;
            email_server::ics::store(c, 1, ICS)?;
            Ok(())
        })
        .unwrap();
    st
}

async fn call(app: &Router, method: &str, uri: &str, form: Option<&str>) -> (StatusCode, String) {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, cookie())
        .header("hx-request", "true");
    if form.is_some() {
        b = b.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    }
    let req = b
        .body(Body::from(form.unwrap_or_default().to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn features_off_render_empty() {
    let s = state("");
    let app = router(s);
    assert_eq!(
        call(&app, "GET", "/threads/100/ai", None).await,
        (StatusCode::OK, String::new())
    );
    assert_eq!(
        call(&app, "GET", "/agenda", None).await,
        (StatusCode::OK, String::new())
    );
    let (st, _) = call(&app, "POST", "/threads/100/ai/draft", None).await;
    assert_eq!(st, StatusCode::CONFLICT);
}

#[tokio::test]
async fn invite_warns_when_organizer_differs_from_sender() {
    let s = state("");
    let app = router(s.clone());
    let (_, html) = call(&app, "GET", "/threads/100/invites", None).await;
    assert!(html.contains("Organizer: ") && html.contains("alice@x.com"));
    assert!(!html.contains("invite-warn"), "{html}");

    s.db.with_conn(|c| {
        let m = NewMessage {
            gm_msgid: 2,
            gm_thrid: 101,
            imap_uid: 8,
            message_id_header: "<m2@x.com>".into(),
            from_addr: "mallory@evil.example".into(),
            to_addrs: vec!["me@b.com".into()],
            subject: "Meeting".into(),
            has_ics: true,
            received_at: 1_700_000_100,
            ..Default::default()
        };
        upsert_message(c, &m, Container::Screener)?;
        email_server::ics::store(c, 2, ICS)?;
        Ok(())
    })
    .unwrap();
    let (_, html) = call(&app, "GET", "/threads/101/invites", None).await;
    assert!(
        html.contains("invite-warn") && html.contains("mallory@evil.example"),
        "{html}"
    );
    let (_, html) = call(&app, "POST", "/invites/2/rsvp", Some("answer=accepted")).await;
    assert!(html.contains("invite-warn"), "{html}");
}

#[tokio::test]
async fn invite_card_and_rsvp_queue_reply() {
    let s = state("");
    let app = router(s.clone());
    let (st, html) = call(&app, "GET", "/threads/100/invites", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        html.contains("Planning") && html.contains("/invites/1/rsvp"),
        "{html}"
    );

    let (st, _) = call(&app, "POST", "/invites/1/rsvp", Some("answer=bogus")).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, html) = call(&app, "POST", "/invites/1/rsvp", Some("answer=accepted")).await;
    assert_eq!(st, StatusCode::OK, "{html}");
    assert!(
        html.contains("You replied") && html.contains("toast-root"),
        "{html}"
    );

    let payload: String =
        s.db.with_conn(|c| Ok(c.query_row("SELECT payload_json FROM outbox", [], |r| r.get(0))?))
            .unwrap();
    let e: OutgoingEmail = serde_json::from_str(&payload).unwrap();
    assert_eq!(e.from, "me@b.com", "answers as the invited identity");
    assert_eq!(e.to, vec!["alice@x.com".to_string()]);
    assert_eq!(e.in_reply_to.as_deref(), Some("<m1@x.com>"));
    let ics = String::from_utf8(e.attachments[0].data.clone()).unwrap();
    assert!(ics.contains("METHOD:REPLY"));
    assert!(ics.contains("ATTENDEE;PARTSTAT=ACCEPTED;CN=\"Me B\":mailto:me@b.com"));
    let (_, html) = call(&app, "GET", "/threads/100/invites", None).await;
    assert!(html.contains("Accepted"), "{html}");
    assert_eq!(
        call(&app, "POST", "/invites/9/rsvp", Some("answer=accepted"))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

type Hits = Arc<Mutex<Vec<Value>>>;

/// Fake Messages API answering by prompt kind, plus a kaihuman webhook.
async fn mock() -> (String, Hits, Hits) {
    let llm: Hits = Hits::default();
    let kai: Hits = Hits::default();
    let (l2, k2) = (llm.clone(), kai.clone());
    let app = Router::new()
        .route(
            "/v1/messages",
            axum::routing::post(move |Json(b): Json<Value>| {
                let l2 = l2.clone();
                async move {
                    let sys = b["system"].as_str().unwrap_or_default().to_string();
                    l2.lock().unwrap().push(b);
                    let text = if sys.contains("triage email") {
                        r#"{"container":"paper-trail","reason":"an invoice"}"#
                    } else if sys.contains("task record") {
                        r#"{"type":"invoice","summary":"Pay pineapple invoice","due_date":"2026-12-15"}"#
                    } else {
                        "Thanks Alice, <paid> today."
                    };
                    Json(json!({"content":[{"type":"text","text":text}],"stop_reason":"end_turn"}))
                }
            }),
        )
        .route(
            "/kai",
            axum::routing::post(move |Json(b): Json<Value>| {
                let k2 = k2.clone();
                async move {
                    k2.lock().unwrap().push(b);
                    Json(json!({"id": "K-1"}))
                }
            }),
        );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (format!("http://{addr}"), llm, kai)
}

#[tokio::test]
async fn ai_suggests_extracts_drafts_and_feeds_kaihuman() {
    let (base, llm, kai) = mock().await;
    let s = state(&format!(
        "[ai]\nenabled = true\nbase_url = \"{base}\"\napi_key_env = \"PATH\"\n\
         [kaihuman]\nenabled = true\nwebhook_url = \"{base}/kai\"\n"
    ));
    let app = router(s.clone());

    let (st, html) = call(&app, "GET", "/threads/100/ai", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(html.contains("/threads/100/ai/triage"), "{html}");

    // Background pass fills the screener suggestion once.
    assert_eq!(
        email_server::triage::ai::triage_pending(&s).await.unwrap(),
        1
    );
    assert_eq!(
        email_server::triage::ai::triage_pending(&s).await.unwrap(),
        0
    );
    let (_, html) = call(&app, "GET", "/threads/100/ai", None).await;
    assert!(
        html.contains("Allow into") && html.contains("paper-trail"),
        "{html}"
    );

    let (st, html) = call(&app, "POST", "/threads/100/ai/extract", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(html.contains("Pay pineapple invoice"), "{html}");

    let (st, html) = call(&app, "POST", "/threads/100/ai/draft", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(html.contains("Thanks Alice, &lt;paid&gt;"), "{html}");
    let (st, html) = call(&app, "POST", "/threads/100/ai/reply", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        html.contains("data-island=\"composer\">Thanks Alice, &lt;paid&gt; today.</textarea>"),
        "{html}"
    );

    let n_llm = llm.lock().unwrap().len();
    assert_eq!(n_llm, 3, "triage + extract + draft; reply reused the cache");
    let (st, _) = call(&app, "POST", "/threads/100/kaihuman", None).await;
    assert_eq!(st, StatusCode::OK);
    let sent = kai.lock().unwrap()[0].clone();
    assert_eq!(sent["extracted"]["type"], "invoice");
    assert_eq!(sent["extracted"]["due_date"], "2026-12-15");
    assert_eq!(
        llm.lock().unwrap().len(),
        n_llm,
        "extraction came from cache"
    );
    let first = llm.lock().unwrap()[0].clone();
    assert_eq!(first["model"], "claude-haiku-5-5");
    assert!(
        first["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("<thread>")
    );
}

// ---- agenda: browser time zone, cache, links ----

mod agenda_cal {
    use super::common::gcal::{self, ev};
    use super::common::{self, gcal::send};
    use axum::http::StatusCode;
    use email_server::calendar::rfc3339_utc;
    use email_server::db::now_unix;

    /// `YYYY-MM-DD` of `ts` shifted by `-tzo` minutes (the browser's `getTimezoneOffset`).
    fn local_date(ts: i64, tzo: i64) -> String {
        rfc3339_utc(ts - tzo * 60)[..10].to_string()
    }

    /// 23:00 UTC of the next UTC day, as the mock's RFC 3339 `Z` time.
    fn event_ts() -> i64 {
        (now_unix().div_euclid(86_400) + 1) * 86_400 + 23 * 3600
    }

    async fn connected() -> (axum::Router, String, std::sync::Arc<gcal::Mock>) {
        let (base, m) = gcal::mock().await;
        let t = event_ts();
        m.events.lock().unwrap().push(ev(
            "a1",
            "Late call",
            &rfc3339_utc(t),
            &rfc3339_utc(t + 1800),
        ));
        let (app, st) = gcal::app(&base);
        gcal::connect(&st);
        (app, common::cookie_for("https://mail.test"), m)
    }

    #[tokio::test]
    async fn tzo_picks_the_local_today_and_day() {
        let (app, ck, _m) = connected().await;
        let t = event_ts();
        for (tzo, hhmm) in [(-600_i64, "09:00"), (720, "11:00")] {
            let r = send(&app, "GET", &format!("/agenda?tzo={tzo}"), &ck, None).await;
            assert_eq!(r.status, StatusCode::OK, "{}", r.text);
            let today = local_date(now_unix(), tzo);
            assert!(
                r.text.contains(&format!(r#"data-today="{today}""#)),
                "tzo {tzo}: {}",
                r.text
            );
            let day = local_date(t, tzo);
            assert!(
                r.text.contains(&format!(r#"data-day="{day}""#)),
                "tzo {tzo}: {}",
                r.text
            );
            assert!(r.text.contains(hhmm), "tzo {tzo}: {}", r.text);
            assert!(r.text.contains("Late call"));
        }
    }

    #[tokio::test]
    async fn tzo_is_clamped_and_garbage_means_utc() {
        let (app, ck, _m) = connected().await;
        let r = send(&app, "GET", "/agenda?tzo=99999", &ck, None).await;
        let today = local_date(now_unix(), 840);
        assert!(r.text.contains(&format!(r#"data-today="{today}""#)));
        let r = send(&app, "GET", "/agenda?tzo=abc", &ck, None).await;
        assert_eq!(r.status, StatusCode::OK);
        let today = local_date(now_unix(), 0);
        assert!(r.text.contains(&format!(r#"data-today="{today}""#)));
    }

    #[tokio::test]
    async fn connected_agenda_reads_the_cache_and_links_to_the_calendar() {
        let (app, ck, m) = connected().await;
        let r = send(&app, "GET", "/agenda?tzo=0", &ck, None).await;
        let day = local_date(event_ts(), 0);
        assert!(
            r.text
                .contains(&format!(r##"href="#calendar?v=day&amp;d={day}""##)),
            "{}",
            r.text
        );
        assert!(r.text.contains(r#"data-ev="a1""#), "{}", r.text);
        assert!(!r.text.contains("calendar.google.com"));
        let lists = m.lists();
        assert!(lists >= 1, "fetched through the store");
        // Second call is served from the cache: no new upstream list.
        let _ = send(&app, "GET", "/agenda?tzo=0", &ck, None).await;
        assert_eq!(m.lists(), lists);
        // The calendar API serves the same rows from the same cache.
        assert!(r.text.contains("Late call"));
    }
}
