//! Rule suggestions after an action (zero plan F2): the action that crosses a bar gets
//! `suggest` in its `/api/v1/actions` result; the ones before it do not. Desktop moves log to
//! `triage_log` too.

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
use email_server::web::api::model::ActionsOut;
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

/// One unread message from an automated sender in Needs answer.
fn notice(st: &AppState, thr: i64, from: &str) {
    st.db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: thr * 10,
                gm_thrid: thr,
                imap_uid: thr as u32,
                message_id_header: format!("<m{thr}@x>"),
                from_addr: from.into(),
                from_name: "Shop".into(),
                to_addrs: vec!["me@gmail.com".into()],
                subject: format!("Your order {thr}"),
                body_text: "hi".into(),
                received_at: 1_000 + thr,
                ..Default::default()
            };
            upsert_message(conn, &m, Container::NeedsAnswer)?;
            Ok(())
        })
        .unwrap();
}

async fn post(app: &Router, uri: &str, body: &str) -> (StatusCode, String) {
    let req = Request::post(uri)
        .header(header::AUTHORIZATION, common::bearer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

async fn done(app: &Router, id: i64) -> ActionsOut {
    let (st, b) = post(
        app,
        "/api/v1/actions",
        &format!(r#"{{"ops":[{{"op":"done","ids":["{id}"]}}]}}"#),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    serde_json::from_str(&b).unwrap()
}

#[tokio::test]
async fn fifth_unread_done_from_one_sender_suggests_a_rule() {
    let (app, st) = ctx();
    for id in 1..=5 {
        notice(&st, id, "noreply@shop.example");
    }
    for id in 1..=4 {
        let out = done(&app, id).await;
        assert!(out.results[0].ok);
        assert!(out.results[0].suggest.is_none(), "op {id}");
    }
    let out = done(&app, 5).await;
    let s = out.results[0].suggest.as_ref().expect("5th Done suggests");
    assert_eq!(s.key, "from:noreply@shop.example");
    assert_eq!(s.actions[0].id, "archive");
    assert_eq!(s.evidence.unopened, 5);

    // Listed, then accepted: a smart rule, applied to matching mail already here.
    notice(&st, 6, "noreply@shop.example");
    let (code, b) = post(&app, "/api/v1/suggestions", "").await;
    assert_eq!(code, StatusCode::METHOD_NOT_ALLOWED, "{b}");
    let req = Request::get("/api/v1/suggestions")
        .header(header::AUTHORIZATION, common::bearer())
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    let list: email_server::zero::suggest::Suggestions = serde_json::from_slice(&b).unwrap();
    assert!(list.items.iter().any(|i| i.key == s.key), "{list:?}");
    let (code, b) = post(
        &app,
        "/api/v1/suggestions/accept",
        r#"{"key":"from:noreply@shop.example","action":"archive","apply":true}"#,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{b}");
    let acc: email_server::zero::suggest::AcceptOut = serde_json::from_str(&b).unwrap();
    assert!(acc.rule_id > 0);
    assert_eq!(acc.applied, 1);
    let c6 = st
        .db
        .with_conn(|c| {
            Ok(email_server::db::threads::get_thread(c, 6)?
                .unwrap()
                .container)
        })
        .unwrap();
    assert_eq!(c6, "done");
    // A rule now exists for the key: no longer suggested.
    let req = Request::get("/api/v1/suggestions")
        .header(header::AUTHORIZATION, common::bearer())
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    let list: email_server::zero::suggest::Suggestions = serde_json::from_slice(&b).unwrap();
    assert!(!list.items.iter().any(|i| i.key == s.key), "{list:?}");
    // Nor its broader siblings over the same threads (`domain:shop.example`).
    assert!(list.items.is_empty(), "{list:?}");
}

async fn list(app: &Router) -> email_server::zero::suggest::Suggestions {
    let req = Request::get("/api/v1/suggestions")
        .header(header::AUTHORIZATION, common::bearer())
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&b).unwrap()
}

#[tokio::test]
async fn dismissing_a_key_also_hides_its_siblings_and_toasts() {
    let (app, st) = ctx();
    for id in 1..=6 {
        notice(&st, id, "noreply@shop.example");
    }
    for id in 1..=5 {
        done(&app, id).await;
    }
    assert!(!list(&app).await.items.is_empty());
    let (code, _) = post(
        &app,
        "/api/v1/suggestions/dismiss",
        r#"{"key":"from:noreply@shop.example"}"#,
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let l = list(&app).await;
    assert!(l.items.is_empty(), "{l:?}");
    assert!(done(&app, 6).await.results[0].suggest.is_none());
}

#[tokio::test]
async fn dismiss_silences_thirty_days_then_for_good() {
    let (app, _st) = ctx();
    let (code, b) = post(
        &app,
        "/api/v1/suggestions/dismiss",
        r#"{"key":"from:a@b.example"}"#,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{b}");
    let d: email_server::zero::suggest::DismissOut = serde_json::from_str(&b).unwrap();
    let now = email_server::db::now_unix();
    assert!(d.until > now + 29 * 86_400 && d.until < now + 31 * 86_400);
    let (_, b) = post(
        &app,
        "/api/v1/suggestions/dismiss",
        r#"{"key":"from:a@b.example"}"#,
    )
    .await;
    let d: email_server::zero::suggest::DismissOut = serde_json::from_str(&b).unwrap();
    assert_eq!(d.until, i64::MAX);
}

#[tokio::test]
async fn desktop_container_route_logs_the_move() {
    let (app, st) = ctx();
    notice(&st, 1, "noreply@shop.example");
    let req = Request::post("/threads/1/container")
        .header(header::COOKIE, common::cookie_for(&st.cfg.server.base_url))
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("container=done"))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert!(res.status().is_success(), "{}", res.status());
    let rows: Vec<(String, String, String, bool, String)> = st
        .db
        .with_conn(|c| {
            let mut s = c.prepare(
                "SELECT from_addr, action, container, opened, via FROM triage_log WHERE gm_thrid = 1",
            )?;
            let v = s
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(v)
        })
        .unwrap();
    assert_eq!(
        rows,
        vec![(
            "noreply@shop.example".into(),
            "done".into(),
            "needs-answer".into(),
            false,
            "key".into()
        )]
    );
}

/// Cookie POST of a desktop form; returns the status and the `HX-Trigger` header.
async fn form(app: &Router, st: &AppState, uri: &str, body: &str) -> (StatusCode, String) {
    let req = Request::post(uri)
        .header(header::COOKIE, common::cookie_for(&st.cfg.server.base_url))
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let t = res
        .headers()
        .get("hx-trigger")
        .map(|v| v.to_str().unwrap().to_string())
        .unwrap_or_default();
    (res.status(), t)
}

#[tokio::test]
async fn stack_move_that_crosses_a_bar_carries_the_suggestion() {
    let (app, st) = ctx();
    for id in 1..=6 {
        notice(&st, id, "noreply@shop.example");
    }
    st.db
        .with_conn(|c| {
            let g = email_server::workflow::Group {
                kind: "sender".into(),
                key: "shop:orders".into(),
                title: "Shop orders".into(),
            };
            for id in 1..=6 {
                email_server::db::workflow::set_group(c, id, Some(&g))?;
            }
            Ok(())
        })
        .unwrap();
    let (code, t) = form(&app, &st, "/groups/move", "key=shop%3Aorders&to=done").await;
    assert!(code.is_success(), "{code}");
    let v: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
    assert!(v.get("mail-changed").is_some(), "{t}");
    assert!(v.get("suggest").is_some(), "{t}");
}

#[tokio::test]
async fn whole_view_bulk_that_crosses_a_bar_carries_the_suggestion() {
    let (app, st) = ctx();
    for id in 1..=6 {
        notice(&st, id, "noreply@shop.example");
    }
    let (code, t) = form(&app, &st, "/view/needs-answer/bulk", "action=trash").await;
    assert!(code.is_success(), "{code}");
    let v: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
    assert_eq!(v["suggest"]["key"], "from:noreply@shop.example", "{t}");
}
