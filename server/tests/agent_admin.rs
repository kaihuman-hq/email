//! `/security/agents` (agent API WP-A, admin page): session + CSRF guard, step-up rules,
//! secrets shown once and stored hashed, kill switches, audit rows, log filter.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::agent::{audit, clients, pause, tokens};
use email_server::config::Config;
use email_server::db::agent_auth::{self as store, GrantRow};
use email_server::db::{self, Db, auth};
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, session};
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const AI: &str = "claude_ai=1";

fn state() -> AppState {
    let cfg = "[server]\nauth_token_env = \"PATH\"\nbase_url = \"http://127.0.0.1:8080\"\n[gmail]\nusername = \"me@gmail.com\"\n";
    let cfg = Arc::new(Config::from_toml_str(cfg).unwrap());
    let (ui_tx, _) = broadcast::channel(8);
    let (imap_tx, _rx) = mpsc::channel(8);
    AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    }
}

struct Reply {
    status: StatusCode,
    location: String,
    body: String,
}

async fn send(app: &Router, req: Request<Body>) -> Reply {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let location = res
        .headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    Reply {
        status,
        location,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

async fn post(app: &Router, cookie: &str, path: &str, body: &str) -> Reply {
    let mut b =
        Request::post(path).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if !cookie.is_empty() {
        b = b.header(header::COOKIE, cookie);
    }
    send(app, b.body(Body::from(body.to_string())).unwrap()).await
}

async fn get(app: &Router, cookie: &str, path: &str) -> Reply {
    let mut b = Request::get(path);
    if !cookie.is_empty() {
        b = b.header(header::COOKIE, cookie);
    }
    send(app, b.body(Body::empty()).unwrap()).await
}

fn set_stepup(st: &AppState, cookie: &str, until: i64) {
    let h = session::hash_id(cookie.split_once('=').unwrap().1);
    st.db
        .with_conn(|c| {
            auth::set_stepup(c, &h, until)?;
            Ok(())
        })
        .unwrap();
}

fn add_client(st: &AppState) -> String {
    st.db
        .with_conn(|c| {
            Ok(clients::create(
                c,
                "Claude",
                &[clients::CLAUDE_AI.to_string()],
                "any",
                db::now_unix(),
            )?
            .0
            .id)
        })
        .unwrap()
}

fn add_grant(st: &AppState, id: &str, client: &str, suspended: bool) {
    let now = db::now_unix();
    st.db
        .with_conn(|c| {
            store::insert_grant(
                c,
                &GrantRow {
                    id: id.into(),
                    client_id: Some(client.into()),
                    personal: false,
                    name: "Claude".into(),
                    scopes: "mail.search".into(),
                    net: "any".into(),
                    created_at: now,
                    expires_at: now + 86_400,
                    last_used_at: None,
                    revoked_at: None,
                    suspended_at: suspended.then_some(now),
                },
            )
        })
        .unwrap();
}

fn grant(st: &AppState, id: &str) -> GrantRow {
    st.db
        .with_conn(|c| store::get_grant(c, id))
        .unwrap()
        .unwrap()
}

fn events(st: &AppState) -> Vec<String> {
    st.db
        .with_conn(|c| audit::list(c, &audit::Filter::default(), 500))
        .unwrap()
        .into_iter()
        .map(|e| e.event)
        .collect()
}

fn passkey(st: &AppState) {
    st.db
        .with_conn(|c| auth::insert_passkey(c, "k1", b"x", -7, 0, "key", 1))
        .unwrap();
}

#[tokio::test]
async fn every_route_needs_a_session() {
    let st = state();
    let app = router(st);
    let r = get(&app, "", "/security/agents").await;
    assert_eq!(
        (r.status, r.location.as_str()),
        (StatusCode::SEE_OTHER, "/login")
    );
    for p in [
        "/security/agents/clients",
        "/security/agents/clients/x/connect",
        "/security/agents/clients/x/disable",
        "/security/agents/grants/x/revoke",
        "/security/agents/grants/x/resume",
        "/security/agents/pause",
        "/security/agents/unpause",
        "/security/agents/revoke-all",
        "/security/agents/personal",
    ] {
        let r = post(&app, "", p, "").await;
        assert_eq!(
            (r.status, r.location.as_str()),
            (StatusCode::SEE_OTHER, "/login"),
            "{p}"
        );
    }
}

#[tokio::test]
async fn cross_site_posts_are_refused() {
    let st = state();
    let app = router(st.clone());
    let c = common::fresh_session_cookie(&st);
    let req = Request::post("/security/agents/pause")
        .header(header::COOKIE, &c)
        .header("sec-fetch-site", "cross-site")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, req).await.status, StatusCode::FORBIDDEN);
    assert!(!st.db.with_conn(|c| pause::is_paused(c)).unwrap());
}

#[tokio::test]
async fn stepup_missing_changes_nothing() {
    let st = state();
    passkey(&st);
    let app = router(st.clone());
    let c = common::fresh_session_cookie(&st);
    let cid = add_client(&st);
    add_grant(&st, "g1", &cid, true);
    st.db.with_conn(|c| pause::set_paused(c, true)).unwrap();
    set_stepup(&st, &c, db::now_unix() - 1);
    let calls = [
        (
            "/security/agents/clients".to_string(),
            format!("name=X&net=any&{AI}"),
        ),
        (
            format!("/security/agents/clients/{cid}/connect"),
            String::new(),
        ),
        ("/security/agents/grants/g1/resume".into(), String::new()),
        ("/security/agents/unpause".into(), String::new()),
        (
            "/security/agents/personal".into(),
            "name=cli&days=3&net=addresses&addresses=203.0.113.7&scope=mail.read".into(),
        ),
    ];
    for (p, b) in calls {
        let r = post(&app, &c, &p, &b).await;
        assert_eq!(r.status, StatusCode::SEE_OTHER, "{p}");
        assert_eq!(r.location, "/security/agents?err=stepup", "{p}");
    }
    st.db
        .with_conn(|c| {
            assert_eq!(store::list_clients(c)?.len(), 1);
            assert_eq!(store::get_client(c, &cid)?.unwrap().connect_until, 0);
            assert!(pause::is_paused(c)?);
            assert_eq!(store::list_grants(c)?.len(), 1);
            Ok(())
        })
        .unwrap();
    assert!(grant(&st, "g1").suspended_at.is_some());
    assert!(events(&st).is_empty());
}

#[tokio::test]
async fn create_client_shows_secret_once_and_stores_only_its_hash() {
    let st = state();
    let app = router(st.clone());
    let c = common::fresh_session_cookie(&st);
    let r = post(
        &app,
        &c,
        "/security/agents/clients",
        "name=Claude+web&net=anthropic&claude_ai=1&claude_com=1&port=33418",
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.location.is_empty());
    assert!(r.body.contains("not shown again"), "{}", r.body);
    let row = st
        .db
        .with_conn(|c| store::list_clients(c))
        .unwrap()
        .remove(0);
    assert_eq!(row.name, "Claude web");
    assert_eq!(row.net, "anthropic");
    assert_eq!(row.redirects.len(), 3);
    assert!(
        row.redirects
            .contains(&"http://localhost:33418/callback".to_string())
    );
    assert!(r.body.contains(&row.id));
    let secret = {
        let i = r.body.find("kms_").expect("secret in page");
        r.body[i..i + 68].to_string()
    };
    assert_eq!(row.secret_hash, tokens::hash(&secret));
    // Never stored in clear anywhere in the clients table.
    st.db
        .with_conn(|c| {
            let n: i64 = c.query_row(
                "SELECT count(*) FROM oauth_clients WHERE instr(id||name||secret_hash||redirects||net, ?1) > 0",
                [&secret],
                |r| r.get(0),
            )?;
            assert_eq!(n, 0);
            Ok(())
        })
        .unwrap();
    // A second view of the page does not show it.
    let again = get(&app, &c, "/security/agents").await;
    assert!(!again.body.contains(&secret));
    assert!(again.body.contains(&row.id));
    // Audit row without the secret.
    assert_eq!(events(&st), ["client_create"]);
    let all = st
        .db
        .with_conn(|c| audit::list(c, &audit::Filter::default(), 10))
        .unwrap();
    assert!(!format!("{all:?}").contains(&secret));
}

#[tokio::test]
async fn create_client_validates() {
    let st = state();
    let app = router(st.clone());
    let c = common::fresh_session_cookie(&st);
    for body in [
        "name=X&net=any",               // no redirect
        "name=X&net=any&port=80",       // privileged port
        "name=X&net=any&port=abc",      // not a number
        "name=&net=any&claude_ai=1",    // no name
        "name=X&net=bogus&claude_ai=1", // bad net
    ] {
        let r = post(&app, &c, "/security/agents/clients", body).await;
        assert_eq!(r.status, StatusCode::SEE_OTHER, "{body}");
        assert!(
            r.location.starts_with("/security/agents?err="),
            "{body}: {}",
            r.location
        );
        assert_ne!(r.location, "/security/agents?err=stepup");
    }
    assert!(
        st.db
            .with_conn(|c| store::list_clients(c))
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn connect_opens_the_window() {
    let st = state();
    let app = router(st.clone());
    let c = common::fresh_session_cookie(&st);
    let cid = add_client(&st);
    let r = post(
        &app,
        &c,
        &format!("/security/agents/clients/{cid}/connect"),
        "",
    )
    .await;
    assert_eq!(r.location, "/security/agents?ok=connect");
    let until = st
        .db
        .with_conn(|c| store::get_client(c, &cid))
        .unwrap()
        .unwrap()
        .connect_until;
    let now = db::now_unix();
    assert!(until > now + 590 && until <= now + clients::WINDOW_SECS + 1);
    assert_eq!(events(&st), ["client_connect"]);
    let page = get(&app, &c, "/security/agents").await;
    assert!(page.body.contains("open until"), "{}", page.body);
}

#[tokio::test]
async fn pause_revoke_all_disable_and_revoke_need_no_stepup() {
    let st = state();
    let app = router(st.clone());
    let c = common::fresh_session_cookie(&st);
    set_stepup(&st, &c, 0);
    let cid = add_client(&st);
    add_grant(&st, "g1", &cid, false);
    add_grant(&st, "g2", &cid, false);
    add_grant(&st, "g3", &cid, false);

    let r = post(&app, &c, "/security/agents/pause", "").await;
    assert_eq!(r.location, "/security/agents?ok=pause");
    assert!(st.db.with_conn(|c| pause::is_paused(c)).unwrap());

    let r = post(&app, &c, "/security/agents/grants/g1/revoke", "").await;
    assert_eq!(r.location, "/security/agents?ok=revoked");
    assert!(grant(&st, "g1").revoked_at.is_some());
    assert!(grant(&st, "g2").revoked_at.is_none());

    let r = post(
        &app,
        &c,
        &format!("/security/agents/clients/{cid}/disable"),
        "",
    )
    .await;
    assert_eq!(r.location, "/security/agents?ok=disabled");
    assert!(
        st.db
            .with_conn(|c| store::get_client(c, &cid))
            .unwrap()
            .unwrap()
            .disabled
    );
    assert!(grant(&st, "g2").revoked_at.is_some());

    let cid2 = add_client(&st);
    add_grant(&st, "g4", &cid2, false);
    let r = post(&app, &c, "/security/agents/revoke-all", "").await;
    assert_eq!(r.location, "/security/agents?ok=revoked_all");
    assert!(grant(&st, "g4").revoked_at.is_some());
    assert_eq!(
        events(&st),
        ["revoke_all", "client_disable", "grant_revoke", "pause"]
    );
}

#[tokio::test]
async fn unpause_and_resume_work_with_stepup() {
    let st = state();
    let app = router(st.clone());
    let c = common::fresh_session_cookie(&st);
    let cid = add_client(&st);
    add_grant(&st, "g1", &cid, true);
    st.db.with_conn(|c| pause::set_paused(c, true)).unwrap();
    let r = post(&app, &c, "/security/agents/unpause", "").await;
    assert_eq!(r.location, "/security/agents?ok=unpause");
    assert!(!st.db.with_conn(|c| pause::is_paused(c)).unwrap());
    let r = post(&app, &c, "/security/agents/grants/g1/resume", "").await;
    assert_eq!(r.location, "/security/agents?ok=resumed");
    assert!(grant(&st, "g1").suspended_at.is_none());
    assert_eq!(events(&st), ["grant_resume", "unpause"]);
}

#[tokio::test]
async fn personal_token_needs_fresh_stepup_and_a_passkey() {
    let st = state();
    let app = router(st.clone());
    let c = common::fresh_session_cookie(&st);
    let body =
        "name=cli&days=3&net=addresses&addresses=203.0.113.7&scope=mail.search&scope=mail.read";

    // No passkey at all.
    let r = post(&app, &c, "/security/agents/personal", body).await;
    assert_eq!(r.location, "/security/agents?err=passkey");

    passkey(&st);
    // Step-up 121 s old.
    set_stepup(&st, &c, db::now_unix() + 600 - 121);
    let r = post(&app, &c, "/security/agents/personal", body).await;
    assert_eq!(r.location, "/security/agents?err=stepup");
    assert!(
        st.db
            .with_conn(|c| store::list_grants(c))
            .unwrap()
            .is_empty()
    );

    // Scopes that a personal token may not hold.
    set_stepup(&st, &c, db::now_unix() + 600);
    for s in ["send.request", "organize.write"] {
        let r = post(
            &app,
            &c,
            "/security/agents/personal",
            &format!(
                "name=cli&days=3&net=addresses&addresses=203.0.113.7&scope=mail.read&scope={s}"
            ),
        )
        .await;
        assert_eq!(r.status, StatusCode::SEE_OTHER, "{s}");
        assert_eq!(r.location, "/security/agents?err=scope", "{s}");
    }
    for (body, err) in [
        (
            "name=cli&days=8&net=addresses&addresses=203.0.113.7&scope=mail.read",
            "life",
        ),
        (
            "name=cli&days=31&net=addresses&addresses=203.0.113.7&scope=mail.read",
            "life",
        ),
        ("name=cli&days=3&net=any&scope=mail.read", "net"),
        ("name=cli&days=3&scope=mail.read", "net"),
        ("name=cli&days=3&net=addresses&scope=mail.read", "addrs"),
        (
            "name=cli&days=3&net=addresses&addresses=0.0.0.0%2F0&scope=mail.read",
            "addrs",
        ),
        (
            "name=cli&days=3&net=addresses&addresses=10.0.0.0%2F8&scope=mail.read",
            "addrs",
        ),
        (
            "name=cli&days=3&net=addresses&addresses=nope&scope=mail.read",
            "addrs",
        ),
    ] {
        let r = post(&app, &c, "/security/agents/personal", body).await;
        assert_eq!(r.location, format!("/security/agents?err={err}"), "{body}");
    }
    assert!(
        st.db
            .with_conn(|c| store::list_grants(c))
            .unwrap()
            .is_empty()
    );

    // Fresh: the token is in the 200 body, once, and stored hashed.
    let r = post(&app, &c, "/security/agents/personal", body).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.location.is_empty());
    let i = r.body.find("kmp_").expect("token in page");
    let raw = r.body[i..i + 68].to_string();
    assert!(r.body.contains("not shown again"));
    let found = st
        .db
        .with_conn(|c| tokens::lookup_bearer(c, &raw, db::now_unix()))
        .unwrap();
    let g = found.expect("token works");
    assert!(g.personal);
    assert_eq!(g.scopes, "mail.search mail.read");
    assert_eq!(g.net, "cidr:203.0.113.7/32");
    assert_eq!(events(&st), ["personal_token"]);
    let all = st
        .db
        .with_conn(|c| audit::list(c, &audit::Filter::default(), 10))
        .unwrap();
    assert!(!format!("{all:?}").contains(&raw));
    let again = get(&app, &c, "/security/agents").await;
    assert!(!again.body.contains(&raw));
}

#[tokio::test]
async fn page_lists_state_and_filters_the_log() {
    let st = state();
    let app = router(st.clone());
    let c = common::fresh_session_cookie(&st);
    let cid = add_client(&st);
    add_grant(&st, "ga", &cid, false);
    add_grant(&st, "gb", &cid, false);
    let now = db::now_unix();
    st.db
        .with_conn(|c| {
            audit::event(c, "ga", "search_mail", "ok", now)?;
            audit::event(c, "gb", "get_thread", "ok", now)?;
            audit::event(c, "gb", "get_thread", "<b>x</b>", now)?;
            Ok(())
        })
        .unwrap();
    let all = get(&app, &c, "/security/agents").await;
    assert_eq!(all.status, StatusCode::OK);
    assert!(all.body.contains("search_mail") && all.body.contains("get_thread"));
    assert!(
        all.body.contains("Agent access is off in config"),
        "{}",
        all.body
    );
    assert!(!all.body.contains("<b>x</b>"));
    assert!(all.body.contains("&lt;b&gt;x&lt;/b&gt;"));
    let f = get(&app, &c, "/security/agents?grant=ga").await;
    assert!(f.body.contains("search_mail"));
    assert!(!f.body.contains("get_thread</td>"), "{}", f.body);
    let e = get(&app, &c, "/security/agents?event=get_thread&day=nonsense").await;
    assert!(e.body.contains("get_thread</td>"));
    assert!(!e.body.contains("search_mail</td>"));
    // A bad day is ignored, not an error.
    assert_eq!(e.status, StatusCode::OK);
}
