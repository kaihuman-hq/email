//! Route tests: in-memory DB, `tower::ServiceExt::oneshot`.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::Container;
use email_server::db::Db;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::imap::ImapCommand;
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, router};
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

// `PATH` is always set, so it serves as the token env var without unsafe `set_var`.
fn token() -> String {
    std::env::var("PATH").unwrap()
}

fn cfg_toml(kaihuman: &str) -> String {
    format!(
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
{kaihuman}
"#
    )
}

struct Ctx {
    app: Router,
    state: AppState,
    imap_rx: mpsc::Receiver<ImapCommand>,
}

fn ctx(kaihuman: &str) -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(&cfg_toml(kaihuman)).unwrap());
    let (ui_tx, _) = broadcast::channel(16);
    let (imap_tx, imap_rx) = mpsc::channel(16);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    state
        .db
        .with_conn(|c| {
            let m = NewMessage {
                gm_msgid: 1,
                gm_thrid: 100,
                imap_uid: 7,
                message_id_header: "<m1@x.com>".into(),
                from_addr: "alice@x.com".into(),
                from_name: "Alice".into(),
                to_addrs: vec!["Me B <me@b.com>".into()],
                subject: "Invoice pineapple".into(),
                body_text: "please pay the pineapple invoice".into(),
                body_html_clean: Some(r#"<p>hi</p><img src="https://t.x/p.gif">"#.into()),
                received_at: 1_700_000_000,
                ..Default::default()
            };
            upsert_message(c, &m, Container::Screener)?;
            Ok(())
        })
        .unwrap();
    Ctx {
        app: router(state.clone()),
        state,
        imap_rx,
    }
}

fn cookie() -> String {
    let hex: String = token().bytes().map(|b| format!("{b:02x}")).collect();
    format!("mail_session={hex}")
}

async fn call(
    app: &Router,
    mut req: Request<Body>,
    authed: bool,
) -> (StatusCode, String, axum::http::HeaderMap) {
    if authed {
        req.headers_mut()
            .insert(header::COOKIE, cookie().parse().unwrap());
    }
    let res = app.clone().oneshot(req).await.unwrap();
    let (st, h) = (res.status(), res.headers().clone());
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned(), h)
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

fn form(method: &str, uri: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn auth_flow() {
    let c = ctx("");
    assert_eq!(call(&c.app, get("/healthz"), false).await.0, StatusCode::OK);
    let (st, _, h) = call(&c.app, get("/containers/screener"), false).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert_eq!(h[header::LOCATION], "/login");
    let mut hx = get("/containers/screener");
    hx.headers_mut()
        .insert("hx-request", "true".parse().unwrap());
    assert_eq!(call(&c.app, hx, false).await.0, StatusCode::UNAUTHORIZED);

    let (st, _, _) = call(&c.app, form("POST", "/login", "token=nope"), false).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, _, h) = call(
        &c.app,
        form("POST", "/login", &format!("token={}", urlenc(&token()))),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    let set = h[header::SET_COOKIE].to_str().unwrap();
    assert!(
        set.contains("HttpOnly") && set.contains("SameSite=Lax"),
        "{set}"
    );
    assert!(set.starts_with(&cookie()));
    assert_eq!(
        call(&c.app, get("/containers/screener"), true).await.0,
        StatusCode::OK
    );
}

fn urlenc(s: &str) -> String {
    s.bytes().map(|b| format!("%{b:02X}")).collect()
}

#[tokio::test]
async fn container_thread_and_search() {
    let c = ctx("");
    let (st, body, _) = call(&c.app, get("/containers/screener"), true).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        body.contains("Invoice pineapple") && body.contains("/screener/decide"),
        "{body}"
    );
    assert_eq!(
        call(&c.app, get("/containers/bogus"), true).await.0,
        StatusCode::BAD_REQUEST
    );

    let (_, body, _) = call(&c.app, get("/sidebar"), true).await;
    assert!(body.contains("Screener") && body.contains("count"));

    let (st, body, _) = call(&c.app, get("/threads/100"), true).await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("sandbox="), "{body}");
    assert!(
        body.contains("data-src=") && body.contains("load-images"),
        "{body}"
    );
    assert!(
        !body.contains("&quot; src=&quot;https"),
        "remote img must be blocked"
    );
    assert_eq!(
        call(&c.app, get("/threads/999"), true).await.0,
        StatusCode::NOT_FOUND
    );

    let (_, body, _) = call(&c.app, get("/search?q=pineap"), true).await;
    assert!(body.contains("Invoice pineapple"), "{body}");
    let (_, body, _) = call(&c.app, get("/search?q=zzzz"), true).await;
    assert!(body.contains("No local results"));
}

#[tokio::test]
async fn move_and_screener_decide() {
    let mut c = ctx("");
    let (st, _, h) = call(
        &c.app,
        form("POST", "/threads/100/container", "container=waiting"),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(h["hx-trigger"], "mail-changed");
    match c.imap_rx.try_recv().unwrap() {
        ImapCommand::SetContainer {
            gm_thrid,
            uids,
            add,
            remove,
        } => {
            assert_eq!((gm_thrid, uids), (100, vec![7]));
            assert_eq!(add, vec!["c/waiting"]);
            for l in ["c/screener", "c/needs-answer", "c/feed", "c/paper-trail"] {
                assert!(remove.contains(&l.to_string()), "{remove:?}");
            }
            assert!(!remove.contains(&"c/waiting".to_string()));
            assert!(!remove.contains(&"\\Inbox".to_string()));
        }
        other => panic!("{other:?}"),
    }
    // To done: drop \Inbox and every c/* label.
    call(
        &c.app,
        form("POST", "/threads/100/container", "container=done"),
        true,
    )
    .await;
    match c.imap_rx.try_recv().unwrap() {
        ImapCommand::SetContainer { add, remove, .. } => {
            assert!(add.is_empty(), "{add:?}");
            assert!(remove.contains(&"\\Inbox".to_string()) && remove.len() == 6);
        }
        other => panic!("{other:?}"),
    }
    // Leaving done: back into \Inbox.
    call(
        &c.app,
        form("POST", "/threads/100/container", "container=waiting"),
        true,
    )
    .await;
    match c.imap_rx.try_recv().unwrap() {
        ImapCommand::SetContainer { add, remove, .. } => {
            assert_eq!(add, vec!["c/waiting", "\\Inbox"]);
            assert_eq!(remove.len(), 4);
        }
        other => panic!("{other:?}"),
    }

    let (st, _, _) = call(
        &c.app,
        form(
            "POST",
            "/screener/decide",
            "gm_thrid=100&action=allow&target=feed&scope=domain",
        ),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (rule, cont) = c
        .state
        .db
        .with_conn(|conn| {
            Ok((
                email_server::db::rules::get_rule(conn, "@x.com")?,
                email_server::db::threads::get_thread(conn, 100)?
                    .unwrap()
                    .container,
            ))
        })
        .unwrap();
    assert_eq!(rule.unwrap().target_container, Container::Feed);
    assert_eq!(cont, "feed");
}

#[tokio::test]
async fn send_and_undo() {
    let c = ctx("");
    // Reply form picks the identity the original was addressed to (me@b.com).
    let (_, body, _) = call(&c.app, get("/compose?thread=100"), true).await;
    assert!(body.contains(r#"value="me@b.com" selected"#), "{body}");
    assert!(body.contains("Re: Invoice pineapple"));

    let (st, body, _) = call(
        &c.app,
        form(
            "POST",
            "/send",
            "from=me%40b.com&to=alice%40x.com&subject=Re%3A+hi&body=**yo**&thread=100",
        ),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("undo-toast"), "{body}");
    let id = body
        .split("data-outbox-id=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_string();
    let row = c
        .state
        .db
        .with_conn(|conn| email_server::db::outbox::get(conn, &id))
        .unwrap()
        .unwrap();
    let mail: email_server::sender::OutgoingEmail =
        serde_json::from_str(&row.payload_json).unwrap();
    assert_eq!(mail.from, "me@b.com");
    assert_eq!(mail.in_reply_to.as_deref(), Some("<m1@x.com>"));
    assert!(mail.html.unwrap().contains("<strong>yo</strong>"));
    assert!(row.send_at > email_server::db::now_unix());

    let (st, _, _) = call(
        &c.app,
        Request::delete(format!("/outbox/{id}"))
            .body(Body::empty())
            .unwrap(),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _, _) = call(
        &c.app,
        Request::delete(format!("/outbox/{id}"))
            .body(Body::empty())
            .unwrap(),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(
        call(&c.app, form("POST", "/send", "to=nobody&body=x"), true)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn kaihuman_promote_via_mock() {
    use axum::routing::post;
    let seen = Arc::new(std::sync::Mutex::new(None));
    let s2 = Arc::clone(&seen);
    let mock = Router::new().route(
        "/ingest",
        post(
            move |h: axum::http::HeaderMap, axum::Json(v): axum::Json<serde_json::Value>| {
                let s2 = Arc::clone(&s2);
                async move {
                    *s2.lock().unwrap() =
                        Some((h[header::AUTHORIZATION].to_str().unwrap().to_string(), v));
                    axum::Json(serde_json::json!({"id": "kh-42"}))
                }
            },
        ),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, mock).await.unwrap() });

    // Disabled by default.
    let off = ctx("");
    assert_eq!(
        call(&off.app, form("POST", "/threads/100/kaihuman", ""), true)
            .await
            .0,
        StatusCode::CONFLICT
    );

    let c = ctx(&format!(
        "[kaihuman]\nenabled = true\nwebhook_url = \"http://{addr}/ingest\"\napi_token_env = \"PATH\"\n"
    ));
    let (st, body, _) = call(&c.app, form("POST", "/threads/100/kaihuman", ""), true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(body.contains("kh-42"));
    let (auth, v) = seen.lock().unwrap().clone().unwrap();
    assert_eq!(auth, format!("Bearer {}", token()));
    assert_eq!(v["source"], "email_client");
    assert_eq!(v["gm_thrid"], "100");
    assert_eq!(v["from"], "alice@x.com");
    assert!(v["extracted"].is_null());
    let r = c
        .state
        .db
        .with_conn(|conn| email_server::db::threads::get_thread(conn, 100))
        .unwrap()
        .unwrap();
    assert_eq!(r.kaihuman_ref.as_deref(), Some("kh-42"));
}

#[tokio::test]
async fn events_stream_emits() {
    let c = ctx("");
    let mut req = get("/events");
    req.headers_mut()
        .insert(header::COOKIE, cookie().parse().unwrap());
    let res = c.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.headers()[header::CONTENT_TYPE], "text/event-stream");
    c.state
        .ui_tx
        .send(email_server::web::UiEvent::NewMail { gm_thrid: 5 })
        .unwrap();
    let mut body = res.into_body();
    let frame = body.frame().await.unwrap().unwrap();
    let text = String::from_utf8_lossy(frame.data_ref().unwrap()).into_owned();
    assert!(
        text.contains("event: new_mail") && text.contains("\"gm_thrid\":5"),
        "{text}"
    );
}

#[tokio::test]
async fn opening_thread_syncs_seen_flag() {
    let mut c = ctx("");
    assert_eq!(
        call(&c.app, get("/threads/100"), true).await.0,
        StatusCode::OK
    );
    match c.imap_rx.try_recv().unwrap() {
        ImapCommand::SetFlags { uids, add, remove } => {
            assert_eq!(uids, vec![7]);
            assert_eq!(add, vec!["\\Seen"]);
            assert!(remove.is_empty());
        }
        other => panic!("{other:?}"),
    }
    // Already read: nothing more to sync.
    call(&c.app, get("/threads/100"), true).await;
    assert!(c.imap_rx.try_recv().is_err());
}

#[tokio::test]
async fn full_imap_channel_does_not_block_move() {
    let c = ctx("");
    while c
        .state
        .imap_tx
        .try_send(ImapCommand::SetFlags {
            uids: vec![1],
            add: vec![],
            remove: vec![],
        })
        .is_ok()
    {}
    let res = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        call(
            &c.app,
            form("POST", "/threads/100/container", "container=feed"),
            true,
        ),
    )
    .await
    .expect("move must not wait on a full IMAP channel");
    assert_eq!(res.0, StatusCode::OK);
    let cont = c
        .state
        .db
        .with_conn(|conn| email_server::db::threads::get_thread(conn, 100))
        .unwrap()
        .unwrap()
        .container;
    assert_eq!(cont, "feed");
    drop(c.imap_rx);
}
