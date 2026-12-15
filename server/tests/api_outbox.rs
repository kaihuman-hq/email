//! Mobile API (WP-S4): `/api/v1/outbox*` and `/threads/{id}/unsubscribe`.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix, outbox, outbox_attachments};
use email_server::imap::ImapCommand;
use email_server::sender::{OutgoingEmail, SenderRegistry};
use email_server::web::AppState;
use email_server::web::api::manage::model::{OutboxOut, RefileOut, ResendOut, UnsubscribeOut};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
[providers.rs]
type = "resend"
api_key_env = "Y"
[[identities]]
email = "me@a.com"
name = "Me"
provider = "rs"
default = true
"#;

struct Ctx {
    app: Router,
    state: AppState,
}

fn ctx() -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, mut rx) = mpsc::channel(64);
    tokio::spawn(async move {
        while let Some(cmd) = rx.recv().await {
            if let ImapCommand::AppendSent { ack: Some(ack), .. } = cmd {
                let _ = ack.send(Ok(()));
            }
        }
    });
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    Ctx {
        app: router(state.clone()),
        state,
    }
}

async fn call(c: &Ctx, method: &str, path: &str) -> (StatusCode, Value) {
    let r = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, common::bearer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::empty())
        .unwrap();
    let res = c.app.clone().oneshot(r).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

fn mail(subject: &str, reply_to: Option<&str>) -> String {
    serde_json::to_string(&OutgoingEmail {
        from: "me@a.com".into(),
        to: vec!["ann@x.example".into()],
        cc: vec!["bo@x.example".into()],
        bcc: vec!["cy@x.example".into()],
        subject: subject.into(),
        text: "Hi Ann".into(),
        in_reply_to: reply_to.map(Into::into),
        ..Default::default()
    })
    .unwrap()
}

fn add_msg(c: &Ctx, thrid: i64, container: Container, headers: &[(&str, &str)]) {
    c.state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: thrid,
                gm_thrid: thrid,
                imap_uid: thrid as u32,
                message_id_header: format!("<m{thrid}@x>"),
                from_addr: "News <news@list.example>".into(),
                subject: format!("subject {thrid}"),
                body_text: "hello".into(),
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000 + thrid,
                headers: headers
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                ..Default::default()
            };
            upsert_message(conn, &m, container)?;
            Ok(())
        })
        .unwrap();
}

fn container_of(c: &Ctx, t: i64) -> String {
    c.state
        .db
        .with_conn(move |x| {
            Ok(email_server::db::threads::get_thread(x, t)?
                .unwrap()
                .container)
        })
        .unwrap()
}

fn enqueue(c: &Ctx, payload: String, send_at: i64) -> String {
    c.state
        .db
        .with_conn(move |x| outbox::enqueue(x, "me@a.com", &payload, send_at))
        .unwrap()
}

#[tokio::test]
async fn lists_send_now_and_unknown_ids() {
    let c = ctx();
    let later = enqueue(&c, mail("Later", None), now_unix() + 7200);
    let failed = enqueue(&c, mail("Broken", None), now_unix() - 5);
    let f2 = failed.clone();
    c.state
        .db
        .with_conn(move |x| outbox::mark_failed(x, &f2, "422 invalid recipient"))
        .unwrap();
    let (st, v) = call(&c, "GET", "/api/v1/outbox").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let o: OutboxOut = serde_json::from_value(v).unwrap();
    assert_eq!(o.scheduled.len(), 1);
    assert_eq!(o.scheduled[0].id, later);
    assert_eq!(o.scheduled[0].to, ["ann@x.example"]);
    assert_eq!(o.failed.len(), 1);
    assert_eq!(o.failed[0].error, "422 invalid recipient");
    assert_eq!(o.failed[0].subject, "Broken");
    assert!(o.unfiled.is_empty());

    let (st, _) = call(&c, "POST", &format!("/api/v1/outbox/{later}/send-now")).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let o: OutboxOut = serde_json::from_value(call(&c, "GET", "/api/v1/outbox").await.1).unwrap();
    assert!(o.scheduled.is_empty(), "no longer scheduled");
    let (st, v) = call(&c, "POST", "/api/v1/outbox/nope/send-now").await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(v["error"]["code"], "not_found");
}

#[tokio::test]
async fn discard_moves_the_thread_back() {
    let c = ctx();
    add_msg(&c, 7, Container::Done, &[]);
    let id = enqueue(&c, mail("Re: x", Some("<m7@x>")), now_unix() - 5);
    let (id2, cmd) = (
        id.clone(),
        json!({"thrid": 7, "prev": "needs-answer", "to": "done"}).to_string(),
    );
    c.state
        .db
        .with_conn(move |x| {
            outbox::mark_failed(x, &id2, "boom")?;
            x.execute(
                "INSERT INTO app_kv (key, value) VALUES (?1, ?2)",
                rusqlite::params![format!("after_send:{id2}"), cmd],
            )?;
            Ok(())
        })
        .unwrap();
    assert_eq!(container_of(&c, 7), "done");
    let (st, _) = call(&c, "POST", &format!("/api/v1/outbox/{id}/discard")).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(container_of(&c, 7), "needs-answer");
    let o: OutboxOut = serde_json::from_value(call(&c, "GET", "/api/v1/outbox").await.1).unwrap();
    assert!(o.failed.is_empty());
    let (st, _) = call(&c, "POST", &format!("/api/v1/outbox/{id}/discard")).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn refile_files_an_unfiled_mail() {
    let c = ctx();
    let id = enqueue(&c, mail("Sent", None), now_unix() - 5);
    let id2 = id.clone();
    c.state
        .db
        .with_conn(move |x| {
            outbox::mark_sent_unarchived(x, &id2, "no Sent folder")?;
            x.execute(
                "UPDATE outbox SET append_tries = ?2 WHERE id = ?1",
                rusqlite::params![id2, outbox::MAX_APPEND_TRIES],
            )?;
            Ok(())
        })
        .unwrap();
    let o: OutboxOut = serde_json::from_value(call(&c, "GET", "/api/v1/outbox").await.1).unwrap();
    assert_eq!(o.unfiled.len(), 1);
    assert_eq!(o.unfiled[0].id, id);
    assert_eq!(o.unfiled[0].error.as_deref(), Some("no Sent folder"));
    let (st, v) = call(&c, "POST", &format!("/api/v1/outbox/{id}/refile")).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let r: RefileOut = serde_json::from_value(v).unwrap();
    assert!(r.filed, "the fake IMAP accepted the APPEND");
    let o: OutboxOut = serde_json::from_value(call(&c, "GET", "/api/v1/outbox").await.1).unwrap();
    assert!(o.unfiled.is_empty());
    let (st, _) = call(&c, "POST", "/api/v1/outbox/nope/refile").await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn resend_prefills_fields_and_uploads() {
    let c = ctx();
    add_msg(&c, 7, Container::Done, &[]);
    let id = enqueue(&c, mail("Re: plan", Some("<m7@x>")), now_unix() - 5);
    let id2 = id.clone();
    let up = c
        .state
        .db
        .with_conn(move |x| {
            outbox::mark_failed(x, &id2, "boom")?;
            let m = outbox_attachments::insert_pending(
                x,
                "plan.pdf",
                "application/pdf",
                b"%PDF",
                now_unix(),
            )?;
            outbox_attachments::attach(x, &id2, std::slice::from_ref(&m.id))?;
            Ok(m)
        })
        .unwrap();
    let (st, v) = call(&c, "GET", &format!("/api/v1/outbox/{id}/resend")).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["uploads"][0]["type"], "application/pdf");
    let r: ResendOut = serde_json::from_value(v).unwrap();
    assert_eq!(r.from, "me@a.com");
    assert_eq!(r.to, ["ann@x.example"]);
    assert_eq!(r.cc, ["bo@x.example"]);
    assert_eq!(r.bcc, ["cy@x.example"]);
    assert_eq!(r.subject, "Re: plan");
    assert_eq!(r.body, "Hi Ann");
    assert_eq!((r.mode.as_str(), r.quote.as_str()), ("reply", "none"));
    assert_eq!(r.thread.as_deref(), Some("7"));
    assert_eq!(r.uploads.len(), 1);
    assert_eq!(r.uploads[0].id, up.id);
    assert_eq!(
        (r.uploads[0].name.as_str(), r.uploads[0].size),
        ("plan.pdf", 4)
    );
    // A queued (not failed) row has nothing to resend.
    let q = enqueue(&c, mail("x", None), now_unix() + 7200);
    let (st, _) = call(&c, "GET", &format!("/api/v1/outbox/{q}/resend")).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

fn outbox_count(c: &Ctx) -> i64 {
    c.state
        .db
        .with_conn(|x| Ok(x.query_row("SELECT count(*) FROM outbox", [], |r| r.get(0))?))
        .unwrap()
}

#[tokio::test]
async fn unsubscribe_mailto_queues_mail_and_moves_to_done() {
    let c = ctx();
    add_msg(
        &c,
        10,
        Container::Feed,
        &[(
            "list-unsubscribe",
            "<mailto:unsub@list.example?subject=remove%20me&body=bye>, <http://insecure.example/u>",
        )],
    );
    let (st, v) = call(&c, "POST", "/api/v1/threads/10/unsubscribe").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let u: UnsubscribeOut = serde_json::from_value(v).unwrap();
    assert_eq!((u.method.as_str(), u.moved_to.as_str()), ("mailto", "done"));
    assert!(u.url.is_none());
    assert_eq!(container_of(&c, 10), "done");
    assert_eq!(outbox_count(&c), 1);
}

#[tokio::test]
async fn unsubscribe_link_hands_the_url_back() {
    let c = ctx();
    add_msg(
        &c,
        11,
        Container::Feed,
        &[("list-unsubscribe", "<https://list.example/u?id=1>")],
    );
    let (st, v) = call(&c, "POST", "/api/v1/threads/11/unsubscribe").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["method"], "link");
    assert_eq!(v["url"], "https://list.example/u?id=1");
    assert_eq!(v["moved_to"], "done");
    assert_eq!(container_of(&c, 11), "done");
    assert_eq!(outbox_count(&c), 0);
    // No header: 400; unknown thread: 404.
    add_msg(&c, 12, Container::Feed, &[]);
    let (st, _) = call(&c, "POST", "/api/v1/threads/12/unsubscribe").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = call(&c, "POST", "/api/v1/threads/99/unsubscribe").await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

/// One-click goes through the same guarded POST as the web: a host that does not resolve to a
/// public address is refused (no fake server can listen on one), and the thread stays put.
#[tokio::test]
async fn unsubscribe_one_click_refuses_non_public_targets() {
    let c = ctx();
    add_msg(
        &c,
        13,
        Container::Feed,
        &[
            ("list-unsubscribe", "<https://localhost/u?id=1>"),
            ("list-unsubscribe-post", "List-Unsubscribe=One-Click"),
        ],
    );
    let (st, v) = call(&c, "POST", "/api/v1/threads/13/unsubscribe").await;
    assert!(!st.is_success(), "{st} {v}");
    assert_eq!(container_of(&c, 13), "feed");
}

#[tokio::test]
async fn paths_need_a_bearer_token() {
    let c = ctx();
    common::api_guard(
        &c.app,
        &c.state,
        &[
            ("GET", "/api/v1/outbox"),
            ("POST", "/api/v1/outbox/x/send-now"),
            ("POST", "/api/v1/outbox/x/discard"),
            ("POST", "/api/v1/outbox/x/refile"),
            ("GET", "/api/v1/outbox/x/resend"),
            ("POST", "/api/v1/threads/1/unsubscribe"),
        ],
    )
    .await;
}

#[test]
fn model_round_trips() {
    let v = json!({
        "scheduled": [{"id":"a","to":["x@y"],"subject":"s","send_at":5}],
        "failed": [{"id":"b","to":[],"subject":"s","error":"e","at":6}],
        "unfiled": [{"id":"c","subject":"s"}],
    });
    let o: OutboxOut = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(serde_json::to_value(&o).unwrap(), v);
    let u = json!({"method":"post","moved_to":"done"});
    let o: UnsubscribeOut = serde_json::from_value(u.clone()).unwrap();
    assert_eq!(serde_json::to_value(&o).unwrap(), u);
    let r = json!({"filed": true});
    assert_eq!(
        serde_json::to_value(serde_json::from_value::<RefileOut>(r.clone()).unwrap()).unwrap(),
        r
    );
}
