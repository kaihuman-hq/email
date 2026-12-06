//! Web Push: settings, subscriptions, pending notes, dispatcher against a mock push service,
//! SSE hello, notify scope.

mod common;
use common::router;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::routing::post;
use email_server::config::Config;
use email_server::db::Container;
use email_server::db::push as store;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Db, now_unix};
use email_server::sender::SenderRegistry;
use email_server::web::notify_routes::compute;
use email_server::web::{AppState, UiEvent};
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn state() -> AppState {
    let toml = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";
    let cfg = Arc::new(Config::from_toml_str(toml).unwrap());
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

fn add(db: &Db, id: i64, from: &str, cont: Container) {
    db.with_conn(|c| {
        let m = NewMessage {
            gm_msgid: id,
            gm_thrid: id,
            imap_uid: id as u32,
            message_id_header: format!("<m{id}@x>"),
            from_addr: from.into(),
            from_name: "Ann".into(),
            subject: format!("subj {id}"),
            body_text: "hello".into(),
            labels: vec!["\\Inbox".into()],
            received_at: 1_700_000_000 + id,
            ..Default::default()
        };
        upsert_message(c, &m, cont)
    })
    .unwrap();
}

fn cookie() -> String {
    let hex: String = std::env::var("PATH")
        .unwrap()
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("mail_session={hex}")
}

async fn call(app: &Router, method: &str, uri: &str, ct: &str, body: &str) -> (StatusCode, String) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, cookie())
        .header(header::CONTENT_TYPE, ct)
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

fn json(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap()
}

type Seen = Arc<Mutex<Vec<(String, HeaderMap)>>>;

/// Mock push service: `/ok` answers 201, `/gone` 410, `/boom` 500.
async fn mock() -> (String, Seen) {
    let seen: Seen = Arc::default();
    let s2 = seen.clone();
    let app = Router::new().route(
        "/{kind}",
        post(
            move |axum::extract::Path(kind): axum::extract::Path<String>, h: HeaderMap| {
                let s = s2.clone();
                async move {
                    s.lock().unwrap().push((kind.clone(), h));
                    match kind.as_str() {
                        "gone" => StatusCode::GONE,
                        "boom" => StatusCode::INTERNAL_SERVER_ERROR,
                        _ => StatusCode::CREATED,
                    }
                }
            },
        ),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (base, seen)
}

#[test]
fn scope_all_covers_every_container_but_trashed() {
    let st = state();
    let me = vec!["me@a.com".to_string()];
    add(&st.db, 1, "ann@x.com", Container::Feed);
    add(&st.db, 2, "ann@x.com", Container::Feed);
    st.db
        .with_conn(|c| {
            c.execute("UPDATE threads SET trashed_at = 5 WHERE gm_thrid = 2", [])?;
            Ok(())
        })
        .unwrap();
    add(&st.db, 3, "ann@x.com", Container::Screener);
    add(&st.db, 4, "me@a.com", Container::Feed);
    st.db
        .with_conn(|c| {
            assert!(compute(c, &me, Some(1), "all")?.notify);
            assert!(!compute(c, &me, Some(1), "important")?.notify);
            assert!(!compute(c, &me, Some(2), "all")?.notify);
            assert!(compute(c, &me, Some(3), "all")?.notify);
            assert!(!compute(c, &me, Some(4), "all")?.notify);
            Ok(())
        })
        .unwrap();
}

#[tokio::test]
async fn settings_subscribe_pending_and_test() {
    let st = state();
    let app = router(st.clone());
    let (code, b) = call(&app, "GET", "/notify/settings", "", "").await;
    assert_eq!(code, StatusCode::OK);
    let j = json(&b);
    assert_eq!(j["scope"], "important");
    assert_eq!(j["push"]["enabled"], true);
    assert_eq!(j["push"]["subscriptions"], 0);
    let key = j["push"]["public_key"].as_str().unwrap().to_string();
    assert_eq!(email_server::push::b64url_decode(&key).unwrap().len(), 65);
    // The generated key is persisted and stable.
    let (_, b2) = call(&app, "GET", "/notify/settings", "", "").await;
    assert_eq!(json(&b2)["push"]["public_key"], key);

    let (code, _) = call(
        &app,
        "POST",
        "/notify/settings",
        "application/x-www-form-urlencoded",
        "scope=all",
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let (_, b) = call(&app, "GET", "/notify/settings", "", "").await;
    assert_eq!(json(&b)["scope"], "all");
    let (code, _) = call(
        &app,
        "POST",
        "/notify/settings",
        "application/json",
        r#"{"scope":"important"}"#,
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let (code, _) = call(
        &app,
        "POST",
        "/notify/settings",
        "application/json",
        r#"{"scope":"x"}"#,
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);

    let bad = r#"{"endpoint":"http://push.example/x","keys":{"p256dh":"a","auth":"b"}}"#;
    let (code, _) = call(&app, "POST", "/push/subscribe", "application/json", bad).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    let evil = r#"{"endpoint":"https://evil.example/x","keys":{"p256dh":"a","auth":"b"}}"#;
    let (code, _) = call(&app, "POST", "/push/subscribe", "application/json", evil).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    let ok =
        r#"{"endpoint":"https://fcm.googleapis.com/fcm/send/x","keys":{"p256dh":"a","auth":"b"}}"#;
    for _ in 0..2 {
        let (code, b) = call(&app, "POST", "/push/subscribe", "application/json", ok).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(json(&b)["subscriptions"], 1);
    }
    let (code, _) = call(
        &app,
        "POST",
        "/push/unsubscribe",
        "application/json",
        r#"{"endpoint":"https://fcm.googleapis.com/fcm/send/x"}"#,
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        st.db.with_conn(|c| store::count_subscriptions(c)).unwrap(),
        0
    );

    let (code, b) = call(&app, "POST", "/notify/test", "", "").await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(json(&b), serde_json::json!({"pushed": 0, "errors": []}));
    let (_, b) = call(&app, "GET", "/notify/pending?since=0", "", "").await;
    let notes = json(&b);
    assert_eq!(notes.as_array().unwrap().len(), 1);
    assert_eq!(notes[0]["title"], "Test notification");
    assert_eq!(notes[0]["body"], "Notifications work on this device.");
    assert!(notes[0]["thrid"].is_null());
    let future = now_unix() + 5;
    let (_, b) = call(
        &app,
        "GET",
        &format!("/notify/pending?since={future}"),
        "",
        "",
    )
    .await;
    assert_eq!(json(&b), serde_json::json!([]));
}

#[test]
fn pending_notes_window_and_limit() {
    let db = Db::open_in_memory().unwrap();
    let now = 100_000;
    db.with_conn(|c| {
        store::add_note(c, now - 700, None, "old", "x")?;
        for i in 0..7 {
            store::add_note(c, now - 60 + i, Some(i), &format!("n{i}"), "x")?;
        }
        let n = store::pending_notes(c, 0, now)?;
        assert_eq!(n.len(), 5);
        assert_eq!(n[0].title, "n6");
        assert_eq!(store::pending_notes(c, now - 55, now)?.len(), 1);
        assert_eq!(store::pending_notes(c, now - 58, now)?.len(), 4);
        store::add_note(c, now - 90_000, None, "ancient", "x")?;
        assert_eq!(store::prune_notes(c, now)?, 1);
        Ok(())
    })
    .unwrap();
}

#[tokio::test]
async fn dispatcher_pushes_vapid_and_prunes_gone_subscriptions() {
    let st = state();
    let (base, seen) = mock().await;
    let ok = format!("{base}/ok");
    let gone = format!("{base}/gone");
    let boom = format!("{base}/boom");
    st.db
        .with_conn(|c| {
            for e in [&ok, &gone, &boom] {
                store::upsert_subscription(
                    c,
                    &store::Subscription {
                        endpoint: e.clone(),
                        p256dh: "a".into(),
                        auth: "b".into(),
                    },
                    1,
                )?;
            }
            Ok(())
        })
        .unwrap();
    add(&st.db, 7, "ann@x.com", Container::Screener);
    tokio::spawn(email_server::push::run_dispatcher(st.clone()));
    // Wait until the dispatcher has subscribed.
    for _ in 0..50 {
        if st.ui_tx.send(UiEvent::NewMail { gm_thrid: 7 }).is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    for _ in 0..100 {
        if seen.lock().unwrap().len() >= 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 3);
    let (_, h) = &seen[0];
    let auth = h.get("authorization").unwrap().to_str().unwrap();
    assert!(auth.starts_with("vapid t="), "{auth}");
    assert!(auth.contains(", k="));
    assert_eq!(h.get("ttl").unwrap(), "86400");
    assert_eq!(h.get("urgency").unwrap(), "high");
    assert_eq!(h.get("content-length").unwrap(), "0");
    let jwt = auth["vapid t=".len()..].split(',').next().unwrap();
    let claims: serde_json::Value = serde_json::from_slice(
        &email_server::push::b64url_decode(jwt.split('.').nth(1).unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(claims["aud"], base);
    assert_eq!(claims["sub"], "mailto:me@gmail.com");

    st.db
        .with_conn(|c| {
            let subs = store::list_subscriptions(c)?;
            let eps: Vec<_> = subs.iter().map(|s| s.endpoint.clone()).collect();
            assert!(
                eps.contains(&ok) && eps.contains(&boom) && !eps.contains(&gone),
                "{eps:?}"
            );
            let err: Option<String> = c.query_row(
                "SELECT last_error FROM push_subscriptions WHERE endpoint = ?1",
                [&boom],
                |r| r.get(0),
            )?;
            assert!(err.unwrap().contains("500"));
            let okat: Option<i64> = c.query_row(
                "SELECT last_ok_at FROM push_subscriptions WHERE endpoint = ?1",
                [&ok],
                |r| r.get(0),
            )?;
            assert!(okat.is_some());
            let notes = store::pending_notes(c, 0, now_unix())?;
            assert_eq!(notes.len(), 1);
            assert_eq!(notes[0].title, "Ann");
            assert_eq!(notes[0].body, "subj 7\nhello");
            assert_eq!(notes[0].thrid, Some(7));
            Ok(())
        })
        .unwrap();
}

#[tokio::test]
async fn events_start_with_hello_and_no_transform() {
    let st = state();
    let app = router(st);
    let req = Request::builder()
        .uri("/events")
        .header(header::COOKIE, cookie())
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(
        res.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-cache, no-transform"
    );
    let mut body = res.into_body();
    let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let text = String::from_utf8(frame.into_data().unwrap().to_vec()).unwrap();
    assert!(text.contains("event: hello"), "{text}");
    let data = text.lines().find_map(|l| l.strip_prefix("data:")).unwrap();
    let j = json(data.trim());
    assert_eq!(j["type"], "hello");
    assert!(j["now"].as_i64().unwrap() > 1_700_000_000);
}
