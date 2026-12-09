//! Route tests: in-memory DB, `tower::ServiceExt::oneshot`.

mod common;
use common::{cookie, router, take_mutation};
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
use email_server::web::AppState;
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

fn hx(mut r: Request<Body>) -> Request<Body> {
    r.headers_mut()
        .insert("hx-request", "true".parse().unwrap());
    r
}

fn add_msg(state: &AppState, msgid: i64, thrid: i64, from: &str, c: Container) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: msgid,
                gm_thrid: thrid,
                imap_uid: msgid as u32 + 10,
                message_id_header: format!("<m{msgid}@x.com>"),
                from_addr: from.into(),
                subject: format!("subject {msgid}"),
                body_text: "hello".into(),
                received_at: 1_700_000_000 + msgid,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

fn container_of(state: &AppState, thrid: i64) -> String {
    state
        .db
        .with_conn(|c| email_server::db::threads::get_thread(c, thrid))
        .unwrap()
        .unwrap()
        .container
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
    // Reopen the one-per-second token gate (A3) instead of sleeping.
    c.state
        .db
        .with_conn(|conn| email_server::db::auth::kv_delete(conn, "token_login_at"))
        .unwrap();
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
    // A new server-side session, not the token (round 3, A2).
    let session = set.split(';').next().unwrap();
    assert!(
        session.starts_with("mail_session=") && session != cookie(),
        "{set}"
    );
    let mut req = get("/containers/screener");
    req.headers_mut()
        .insert(header::COOKIE, session.parse().unwrap());
    assert_eq!(call(&c.app, req, false).await.0, StatusCode::OK);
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

    let (st, body, _) = call(&c.app, hx(get("/threads/100")), true).await;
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
    assert!(body.contains("Invoice <mark>pineap</mark>ple"), "{body}");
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
    match take_mutation(&c.state, &mut c.imap_rx).unwrap() {
        ImapCommand::SetLabels {
            gm_thrid,
            uids,
            add,
            remove,
        } => {
            assert_eq!((gm_thrid, uids), (Some(100), vec![7]));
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
    match take_mutation(&c.state, &mut c.imap_rx).unwrap() {
        ImapCommand::SetLabels { add, remove, .. } => {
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
    match take_mutation(&c.state, &mut c.imap_rx).unwrap() {
        ImapCommand::SetLabels { add, remove, .. } => {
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
    // Strict addr-spec in To, Cc and Bcc.
    for body in [
        "to=a%40x.com&cc=b%40y&body=x",
        "to=a%40x.com&bcc=%22q%22%40y.com&body=x",
        "to=a%40x.com%0D%0ABcc%3A+z%40y.com&body=x",
        "to=a+b%40x.com&body=x",
    ] {
        assert_eq!(
            call(&c.app, form("POST", "/send", body), true).await.0,
            StatusCode::BAD_REQUEST,
            "{body}"
        );
    }
}

#[tokio::test]
async fn send_drops_unsafe_message_ids() {
    let c = ctx("");
    c.state
        .db
        .with_conn(|conn| {
            conn.execute(
                "UPDATE messages SET message_id_header = '<m1@x.com> <evil@x.com>',
                        references_header = '<ok@x.com> bad\u{1}id'
                 WHERE gm_thrid = 100",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    let (st, body, _) = call(
        &c.app,
        form(
            "POST",
            "/send",
            "from=me%40b.com&to=alice%40x.com&body=yo&thread=100",
        ),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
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
    assert_eq!(mail.in_reply_to, None);
    assert_eq!(mail.references, ["<ok@x.com>"]);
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
    assert!(
        !body.contains("href="),
        "no link without entity_url: {body}"
    );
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
    let hello = body.frame().await.unwrap().unwrap();
    assert!(String::from_utf8_lossy(hello.data_ref().unwrap()).contains("event: hello"));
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
        call(&c.app, hx(get("/threads/100")), true).await.0,
        StatusCode::OK
    );
    match take_mutation(&c.state, &mut c.imap_rx).unwrap() {
        ImapCommand::SetFlags { uids, add, remove } => {
            assert_eq!(uids, vec![7]);
            assert_eq!(add, vec!["\\Seen"]);
            assert!(remove.is_empty());
        }
        other => panic!("{other:?}"),
    }
    // Already read: nothing more to sync.
    call(&c.app, get("/threads/100"), true).await;
    assert!(take_mutation(&c.state, &mut c.imap_rx).is_none());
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

#[tokio::test]
async fn kaihuman_badge_links_with_entity_url() {
    let c = ctx("[kaihuman]\nentity_url = \"https://kh.example/e/{id}\"\n");
    c.state
        .db
        .with_conn(|conn| email_server::db::threads::set_kaihuman_ref(conn, 100, "kh 7"))
        .unwrap();
    let (_, body, _) = call(&c.app, hx(get("/threads/100")), true).await;
    assert!(
        body.contains(r#"href="https://kh.example/e/kh%207""#),
        "{body}"
    );
}

#[tokio::test]
async fn thread_deep_link_renders_shell() {
    let c = ctx("");
    // Direct navigation (no HX-Request): full app shell that loads the thread.
    let (st, body, h) = call(&c.app, get("/threads/100"), true).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        h[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    assert!(body.contains("id=\"sidebar\""), "{body}");
    assert!(body.contains("hx-get=\"/threads/100\""), "{body}");
    assert!(body.contains("/containers/screener"), "{body}");
    assert!(!body.contains("sandbox="), "shell, not fragment");
    assert_eq!(h[header::VARY], "HX-Request");
    let (_, _, h) = call(&c.app, hx(get("/threads/100")), true).await;
    assert_eq!(h[header::VARY], "HX-Request");
    // Unknown thread still 404s.
    assert_eq!(
        call(&c.app, get("/threads/999"), true).await.0,
        StatusCode::NOT_FOUND
    );
    // Unauthenticated deep link → login redirect, not the shell.
    let (st, _, _) = call(&c.app, get("/threads/100"), false).await;
    assert_ne!(st, StatusCode::OK);
}

#[tokio::test]
async fn screener_view_hint_and_sender_wide_decide() {
    let c = ctx("");
    add_msg(&c.state, 2, 101, "alice@x.com", Container::Screener);
    add_msg(&c.state, 3, 102, "bob@y.com", Container::Screener);
    add_msg(&c.state, 4, 103, "carol@z.com", Container::Screener);
    add_msg(&c.state, 5, 104, "dave@w.com", Container::NeedsAnswer);
    c.state
        .db
        .with_conn(|conn| email_server::db::threads::set_suggest_feed(conn, 102, true))
        .unwrap();

    let (_, body, _) = call(&c.app, hx(get("/containers/screener")), true).await;
    assert!(body.contains("screener-bulk"), "{body}");
    assert!(
        body.contains("alice@x.com") && body.contains("bob@y.com"),
        "{body}"
    );
    assert_eq!(body.matches("class=\"hint\"").count(), 1, "{body}");
    assert!(body.contains(r#"<option value="feed" selected>"#), "{body}");

    // Allowing alice routes every screener thread from her.
    let (st, _, h) = call(
        &c.app,
        form(
            "POST",
            "/screener/decide",
            "gm_thrid=100&action=allow&target=paper-trail",
        ),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(h["hx-trigger"], "mail-changed");
    assert_eq!(container_of(&c.state, 100), "paper-trail");
    assert_eq!(container_of(&c.state, 101), "paper-trail");
    assert_eq!(container_of(&c.state, 102), "screener");

    // Bulk block.
    let (st, body, _) = call(
        &c.app,
        form(
            "POST",
            "/screener/decide",
            "gm_thrid=102&gm_thrid=103&gm_thrid=102&action=block",
        ),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(
        body.contains("2 rule(s) saved, 2 thread(s) moved"),
        "{body}"
    );
    assert_eq!(container_of(&c.state, 102), "done");
    assert_eq!(container_of(&c.state, 103), "done");
    assert_eq!(container_of(&c.state, 104), "needs-answer");
    let rules = c
        .state
        .db
        .with_conn(|c| email_server::db::rules::list_rules(c))
        .unwrap();
    let pats: Vec<_> = rules.iter().map(|r| r.pattern.as_str()).collect();
    assert_eq!(pats, ["alice@x.com", "bob@y.com", "carol@z.com"]);

    // Nothing selected → 400.
    let (st, _, _) = call(
        &c.app,
        form("POST", "/screener/decide", "action=block"),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rules_view_lists_and_deletes() {
    let c = ctx("");
    c.state
        .db
        .with_conn(|conn| {
            use email_server::db::rules::{RuleAction, upsert_rule};
            upsert_rule(conn, "@news.com", RuleAction::Allow, Container::Feed)?;
            upsert_rule(conn, "spam@bad.com", RuleAction::Block, Container::Done)?;
            Ok(())
        })
        .unwrap();
    let (st, body, _) = call(&c.app, hx(get("/rules")), true).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        body.contains("@news.com") && body.contains("spam@bad.com"),
        "{body}"
    );
    assert!(body.contains("hx-delete=\"/rules/%40news.com\""), "{body}");

    let (st, body, h) = call(
        &c.app,
        Request::delete("/rules/%40news.com")
            .body(Body::empty())
            .unwrap(),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(h["hx-trigger"], "mail-changed");
    assert!(
        !body.contains("@news.com") && body.contains("spam@bad.com"),
        "{body}"
    );
    let (st, _, _) = call(
        &c.app,
        Request::delete("/rules/nope%40x.com")
            .body(Body::empty())
            .unwrap(),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (_, body, _) = call(&c.app, hx(get("/sidebar")), true).await;
    assert!(body.contains("hx-get=\"/smart-rules\""), "{body}");
}

#[tokio::test]
async fn default_view_counts_and_row_meta() {
    let c = ctx("");
    // The shell is the same with Screener mail (no oracle for mailbox state): the first list is
    // always Needs answer (the phone tab bar links every container statically).
    let (_, shell, _) = call(&c.app, get("/"), true).await;
    assert!(
        shell.contains(
            r#"<section id="list" aria-label="Conversations" hx-get="/containers/needs-answer""#
        ),
        "{shell}"
    );
    // Thread 200: Bob writes (with attachment), then I reply; the row shows Bob.
    c.state
        .db
        .with_conn(|conn| {
            for (id, from, name, att) in [
                (20, "bob@y.com", "Bob", true),
                (21, "me@a.com", "Me", false),
            ] {
                let m = NewMessage {
                    gm_msgid: id,
                    gm_thrid: 200,
                    imap_uid: id as u32,
                    message_id_header: format!("<m{id}@y.com>"),
                    from_addr: from.into(),
                    from_name: name.into(),
                    subject: "Lunch".into(),
                    body_text: "hi".into(),
                    has_attachments: att,
                    received_at: 1_700_000_000 + id,
                    // My reply is proven mine by Gmail's `\Sent` label (X7).
                    labels: if att { vec![] } else { vec!["\\Sent".into()] },
                    ..Default::default()
                };
                upsert_message(conn, &m, Container::NeedsAnswer)?;
            }
            Ok(())
        })
        .unwrap();
    let (_, body, _) = call(&c.app, hx(get("/containers/needs-answer")), true).await;
    assert!(body.contains(">Bob<") && !body.contains(">Me<"), "{body}");
    assert!(
        body.contains("Has attachments") && body.contains("msg-count"),
        "{body}"
    );
    // Unread badge per container.
    let (_, body, _) = call(&c.app, hx(get("/sidebar")), true).await;
    assert!(body.contains("count-unread"), "{body}");
    // Empty search is a prompt, not "no results".
    let (_, body, _) = call(&c.app, hx(get("/search?q=")), true).await;
    assert!(body.contains("Type to search") && !body.contains("No local results"));
    // With the Screener empty, the shell is unchanged.
    c.state
        .db
        .with_conn(|conn| email_server::db::threads::set_container(conn, 100, Container::Done))
        .unwrap();
    let (_, body2, _) = call(&c.app, get("/"), true).await;
    assert_eq!(shell, body2, "shell must not depend on mailbox state");
}

#[tokio::test]
async fn preview_does_not_mark_read_or_sync() {
    let mut c = ctx("");
    let unread = |c: &Ctx| {
        c.state
            .db
            .with_conn(|conn| email_server::db::threads::get_thread(conn, 100))
            .unwrap()
            .unwrap()
            .unread_count
    };
    assert!(unread(&c) > 0);
    let (st, body, _) = call(&c.app, hx(get("/threads/100?preview=1")), true).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        body.contains("class=\"preview\"")
            && body.contains("preview-body")
            && body.contains("<iframe sandbox="),
        "{body}"
    );
    assert!(unread(&c) > 0, "preview must not mark read");
    assert!(
        take_mutation(&c.state, &mut c.imap_rx).is_none(),
        "preview must not queue IMAP"
    );
    // A normal open still marks it read.
    call(&c.app, hx(get("/threads/100")), true).await;
    assert_eq!(unread(&c), 0);
    // Unknown thread.
    assert_eq!(
        call(&c.app, hx(get("/threads/999?preview=1")), true)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn workflow_lists_sidebar_and_thread_hooks() {
    use email_server::db::workflow as wf;
    use email_server::workflow::Group;
    let c = ctx("");
    for (msgid, thrid) in [(30, 300), (31, 301)] {
        c.state
            .db
            .with_conn(|conn| {
                let m = NewMessage {
                    gm_msgid: msgid,
                    gm_thrid: thrid,
                    imap_uid: msgid as u32,
                    message_id_header: format!("<m{msgid}@x.com>"),
                    from_addr: "notifications@github.com".into(),
                    subject: format!("[o/r] Thing (PR #{thrid})"),
                    body_text: "hello".into(),
                    labels: vec!["Work".into()],
                    received_at: 1_700_000_000 + msgid,
                    ..Default::default()
                };
                upsert_message(conn, &m, Container::NeedsAnswer)?;
                let g = Group {
                    kind: "github".into(),
                    key: "github:o/r".into(),
                    title: "o/r".into(),
                };
                wf::set_group(conn, thrid, Some(&g))?;
                Ok(())
            })
            .unwrap();
    }
    c.state
        .db
        .with_conn(|conn| wf::set_needs_action(conn, 300, true))
        .unwrap();

    let (_, body, _) = call(&c.app, hx(get("/containers/needs-answer")), true).await;
    assert!(
        body.contains(r#"<li class="stack" id="s-github:o/r" data-stack="github:o/r" data-source="github" data-container="needs-answer" role="none">"#),
        "{body}"
    );
    assert!(
        body.contains(r#"data-needs="1""#) && body.contains("1 need you"),
        "{body}"
    );
    assert!(
        body.contains("chip chip-label") && !body.contains("row-actions"),
        "{body}"
    );

    let (_, body, _) = call(&c.app, hx(get("/view/needs-action")), true).await;
    assert!(
        body.contains("Needs you") && body.contains(r#"data-container="""#),
        "{body}"
    );
    assert!(
        body.contains(r#"data-thrid="300""#) && !body.contains(r#"data-thrid="301""#),
        "{body}"
    );
    assert!(!body.contains(r#"class="stack""#), "{body}");

    let (_, body, _) = call(&c.app, hx(get("/view/label?label=Work")), true).await;
    assert!(body.contains("Conversations you tagged Work."), "{body}");
    assert!(
        body.contains(r#"data-thrid="300""#) && body.contains(r#"data-thrid="301""#),
        "{body}"
    );
    let (st, body, _) = call(&c.app, hx(get("/view/label?label=Nope")), true).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        body.contains("class=\"empty empty-rich\" data-view=\"label\""),
        "{body}"
    );

    let (_, body, _) = call(&c.app, hx(get("/sidebar")), true).await;
    for want in [
        "label-link",
        r#"hx-get="/view/needs-action""#,
        "count-needs",
        r#"hx-get="/view/label?label=Work""#,
        r#"hx-get="/spam""#,
        r#"hx-get="/smart-rules""#,
        r#"id="agenda""#,
        "label-dot",
        r#"title="Label Work: conversations you tagged Work.""#,
        r#"title="Needs you: conversations you flagged"#,
        r#"title="Records: receipts, confirmations and notifications you keep but don't act on."#,
        r#"title="Spam: "#,
        r#"title="Rules: "#,
    ] {
        assert!(body.contains(want), "missing {want}: {body}");
    }

    let (_, body, _) = call(&c.app, hx(get("/threads/300")), true).await;
    for want in [
        "data-needs=\"1\"",
        "data-labels=\"[&quot;Work&quot;]\"",
        "chip chip-label",
        r#"data-act="label""#,
        // v20: the invite slot is inlined (no lazy request); AI stays lazy.
        r#"class="invites""#,
        r#"hx-get="/threads/300/ai""#,
    ] {
        assert!(body.contains(want), "missing {want}: {body}");
    }
    // Both slots answer with an empty body when their feature is off.
    for u in ["/threads/300/ai", "/threads/300/invites"] {
        let (st, body, _) = call(&c.app, hx(get(u)), true).await;
        assert!(st == StatusCode::OK && body.is_empty(), "{u}: {st} {body}");
    }

    let (_, body, _) = call(&c.app, hx(get("/smart-rules")), true).await;
    assert!(
        body.contains("rule-editor") && body.contains("No smart rules yet"),
        "{body}"
    );
    let (_, body, _) = call(&c.app, hx(get("/rules")), true).await;
    assert!(
        body.contains("nav class=\"tabs\"") && body.contains("hx-get=\"/smart-rules\""),
        "{body}"
    );
}

#[tokio::test]
async fn unknown_fragment_request_is_not_answered_with_the_shell() {
    let c = ctx("");
    // Direct navigation to an unknown path: client-side fallback shell.
    let (st, body, _) = call(&c.app, get("/nope"), true).await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("id=\"sidebar\""), "{body}");
    // An htmx fragment request must never get the shell (it would nest inside the page).
    let (st, body, h) = call(&c.app, hx(get("/nope")), true).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert!(!body.contains("id=\"sidebar\""), "{body}");
    assert_eq!(h[header::VARY], "HX-Request");
}

/// Cloudflare Pages serves `index.html` for every path its Function does not take: all
/// backend routes must go through the Function, or a fragment request gets the whole shell.
#[test]
fn pages_routes_send_everything_but_static_files_to_the_backend() {
    let raw = include_str!("../../web/public/_routes.json");
    let v: serde_json::Value = serde_json::from_str(raw).unwrap();
    assert_eq!(v["include"], serde_json::json!(["/*"]), "{raw}");
    let ex: Vec<&str> = v["exclude"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    assert!(ex.contains(&"/assets/*"), "{raw}");
    assert!(
        ex.iter()
            .all(|p| p.starts_with("/assets/") || p.contains('.')),
        "only static files: {raw}"
    );
}

/// List refreshes are morphed by id: every list item needs a stable one.
#[tokio::test]
async fn list_rows_carry_stable_ids() {
    let c = ctx("");
    add_msg(&c.state, 7, 700, "new@sender.com", Container::Screener);
    add_msg(&c.state, 8, 800, "a@b.com", Container::NeedsAnswer);
    let (_, body, _) = call(&c.app, hx(get("/containers/screener")), true).await;
    assert!(
        body.contains(r#"<li class="screener-row" id="t-700">"#),
        "{body}"
    );
    let (_, body, _) = call(&c.app, hx(get("/containers/needs-answer")), true).await;
    assert!(
        body.contains(r#"<li role="option" id="t-800" aria-selected="true">"#),
        "{body}"
    );
    let (_, body, _) = call(&c.app, hx(get("/search?q=subject")), true).await;
    assert!(
        body.contains(r#"<li role="option" id="t-800" aria-selected="true">"#),
        "{body}"
    );
}

fn post_form(uri: &str, body: &str) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn seed_rules(c: &Ctx) {
    c.state
        .db
        .with_conn(|conn| {
            use email_server::db::rules::{RuleAction, upsert_rule};
            upsert_rule(conn, "@news.com", RuleAction::Allow, Container::Feed)?;
            upsert_rule(conn, "spam@news.com", RuleAction::Block, Container::Done)?;
            upsert_rule(
                conn,
                "bob@co.org",
                RuleAction::Allow,
                Container::NeedsAnswer,
            )?;
            Ok(())
        })
        .unwrap();
}

#[tokio::test]
async fn rules_view_filters_groups_and_fragment() {
    let c = ctx("");
    seed_rules(&c);
    let (_, body, _) = call(&c.app, hx(get("/rules?q=bob")), true).await;
    assert!(
        body.contains("bob@co.org") && !body.contains("spam@news.com"),
        "{body}"
    );
    assert!(
        body.contains("type=\"search\""),
        "full view has the filter form"
    );
    let (_, body, _) = call(
        &c.app,
        hx(get("/rules?domain=news.com&decision=block")),
        true,
    )
    .await;
    assert!(
        body.contains("spam@news.com") && !body.contains("bob@co.org"),
        "{body}"
    );
    assert!(!body.contains("hx-delete=\"/rules/%40news.com\""), "{body}");
    let (_, body, _) = call(&c.app, hx(get("/rules?group=domain")), true).await;
    assert!(
        body.contains("<details") && body.contains("news.com"),
        "{body}"
    );
    assert!(body.contains("(2)"), "group count: {body}");
    let mut r = hx(get("/rules?q=zzz"));
    r.headers_mut()
        .insert("hx-target", "rules-body".parse().unwrap());
    let (st, body, _) = call(&c.app, r, true).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        !body.contains("type=\"search\"") && body.contains("No rules match"),
        "{body}"
    );
    let (st, _, _) = call(&c.app, hx(get("/rules?decision=maybe")), true).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rules_bulk_set_delete_and_auth() {
    let c = ctx("");
    seed_rules(&c);
    let form = "pattern=%40news.com&pattern=bob%40co.org&action=set&decision=block";
    assert_eq!(
        call(&c.app, post_form("/rules/bulk", form), false).await.0,
        StatusCode::SEE_OTHER
    );
    let (st, body, h) = call(&c.app, post_form("/rules/bulk", form), true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(h["hx-trigger"], "mail-changed");
    let list = c
        .state
        .db
        .with_conn(|conn| email_server::db::rules::list_rules(conn))
        .unwrap();
    let blocked = list.iter().filter(|r| r.action.as_str() == "block").count();
    assert_eq!(blocked, 3);
    // The screener thread from alice@x.com is untouched; a covered one moves.
    c.state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: 2,
                gm_thrid: 101,
                imap_uid: 8,
                message_id_header: "<m2@x.com>".into(),
                from_addr: "z@news.com".into(),
                subject: "hello".into(),
                received_at: 1_700_000_100,
                ..Default::default()
            };
            upsert_message(conn, &m, Container::Screener)?;
            Ok(())
        })
        .unwrap();
    let (st, _, _) = call(
        &c.app,
        post_form(
            "/rules/bulk",
            "pattern=%40news.com&action=set&decision=allow&target=feed",
        ),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let cont = c
        .state
        .db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT container FROM threads WHERE gm_thrid = 101",
                [],
                |r| r.get::<_, String>(0),
            )?)
        })
        .unwrap();
    assert_eq!(cont, "feed");

    let (st, body, _) = call(
        &c.app,
        post_form(
            "/rules/bulk",
            "pattern=%40news.com&pattern=nope%40x.com&action=delete",
        ),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        !body.contains("hx-delete=\"/rules/%40news.com\"") && body.contains("bob@co.org"),
        "{body}"
    );
    for bad in [
        "action=delete",
        "pattern=a%40b.c&action=nuke",
        "pattern=a%40b.c&action=set&decision=maybe",
        "pattern=a%40b.c&action=set",
    ] {
        let (st, _, _) = call(&c.app, post_form("/rules/bulk", bad), true).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{bad}");
    }
}

#[tokio::test]
async fn rows_show_sender_mail_count() {
    let c = ctx("");
    for (msgid, thrid, from) in [
        (50, 500, "Ann@Example.com"),
        (51, 501, "ann@example.com"),
        (52, 502, "ann@example.com"),
        (53, 503, "solo@example.com"),
    ] {
        c.state
            .db
            .with_conn(|conn| {
                let m = NewMessage {
                    gm_msgid: msgid,
                    gm_thrid: thrid,
                    imap_uid: msgid as u32,
                    message_id_header: format!("<m{msgid}@x.com>"),
                    from_addr: from.into(),
                    subject: format!("Hello {thrid}"),
                    body_text: "hi".into(),
                    received_at: 1_700_000_000 + msgid,
                    ..Default::default()
                };
                upsert_message(conn, &m, Container::NeedsAnswer)?;
                Ok(())
            })
            .unwrap();
    }
    let (_, body, _) = call(&c.app, hx(get("/containers/needs-answer")), true).await;
    // Single-message threads: no count badge; the ring carries sender activity.
    assert!(!body.contains("av-n"), "{body}");
    assert!(
        body.contains(r#"class="lead act-lo" title="3 emails from this sender""#),
        "{body}"
    );
    assert!(
        body.contains(r#"title="1 email from this sender""#),
        "{body}"
    );
}

async fn sent_mail(c: &Ctx, body: &str) -> email_server::sender::OutgoingEmail {
    let (st, res, _) = call(&c.app, form("POST", "/send", body), true).await;
    assert_eq!(st, StatusCode::OK, "{res}");
    let id = res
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
    serde_json::from_str(&row.payload_json).unwrap()
}

#[tokio::test]
async fn reply_view_modes_and_quotes() {
    let c = ctx("");
    let (_, body, _) = call(&c.app, get("/compose?thread=100"), true).await;
    assert!(
        body.contains(r#"name="mode" value="reply" checked"#),
        "{body}"
    );
    assert!(
        body.contains(r#"name="quote" value="below" checked"#),
        "{body}"
    );
    assert!(body.contains("data-reply-ctx"), "{body}");
    assert!(body.contains("please pay the pineapple invoice"), "{body}");
    assert!(body.contains("data-send-summary"), "{body}");
    assert!(body.contains("threaded in Gmail"), "{body}");
    let (_, body, _) = call(&c.app, get("/compose?thread=100&mode=forward"), true).await;
    assert!(
        body.contains(r#"name="mode" value="forward" checked"#),
        "{body}"
    );
    assert!(body.contains(r#"value="Fwd: Invoice pineapple""#), "{body}");

    // Default: Gmail-style quote below, in the browser's offset; HTML keeps the original.
    let orig = "please+pay+the+pineapple+invoice";
    let m = sent_mail(
        &c,
        &format!(
            "to=alice%40x.com&subject=Re&body=yo&thread=100&tz=60&quote=below&quote_body={orig}"
        ),
    )
    .await;
    assert_eq!(
        m.text,
        "yo\n\nOn Tue, 14 Nov 2023 at 23:13, Alice <alice@x.com> wrote:\n\n> please pay the pineapple invoice\n"
    );
    let html = m.html.unwrap();
    assert!(html.contains("<blockquote class=\"gmail_quote\""), "{html}");
    assert!(html.contains("<p>hi</p>"), "{html}");
    assert_eq!(m.in_reply_to.as_deref(), Some("<m1@x.com>"));

    // No quote: only the reply.
    let m = sent_mail(&c, "to=alice%40x.com&body=yo&thread=100&quote=none").await;
    assert_eq!(m.text, "yo");
    assert!(!m.html.unwrap().contains("gmail_quote"));

    // Edited quote / selection: plain text replaces the original.
    let m = sent_mail(
        &c,
        "to=alice%40x.com&body=yo&thread=100&quote=selection&quote_body=the+pineapple",
    )
    .await;
    assert!(
        m.text.ends_with("wrote:\n\n> the pineapple\n"),
        "{}",
        m.text
    );
    assert!(!m.html.unwrap().contains("<p>hi</p>"));

    // Forward: header block, still threaded.
    let m = sent_mail(
        &c,
        "to=bo%40y.com&subject=Fwd&body=fyi&thread=100&mode=forward",
    )
    .await;
    assert!(
        m.text.starts_with(
            "fyi\n\n---------- Forwarded message ---------\nFrom: Alice <alice@x.com>\n"
        ),
        "{}",
        m.text
    );
    assert!(
        m.text.contains("please pay the pineapple invoice"),
        "{}",
        m.text
    );
}
