//! Agent API test helpers (WP-A): an enabled state, the router with a proxy secret and an echo
//! `/mcp`, a registered client and a full authorize -> consent -> token flow.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::Extension;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::routing::post;
use email_server::agent::clients;
use email_server::agent::contract::Grant;
use email_server::agent::tokens;
use email_server::config::Config;
use email_server::db::agent_auth::{self as store, ClientRow};
use email_server::db::{self, Db, auth};
use email_server::sender::SenderRegistry;
use email_server::web::{self, AppState};
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

pub const SECRET: &str = "proxy-s3cret";
pub const BASE: &str = "https://mail.example";
pub const RES: &str = "https://mail.example/mcp";
pub const VERIFIER: &str = "test-verifier-0123456789-0123456789-0123456789-xyz";
pub const ANTHROPIC_IP: &str = "160.79.104.10";

pub fn state_with(enabled: bool, cidrs: &[&str]) -> AppState {
    let cidrs: Vec<String> = cidrs.iter().map(|c| format!("\"{c}\"")).collect();
    let cfg = format!(
        "[server]\nauth_token_env = \"PATH\"\nbase_url = \"{BASE}\"\n[gmail]\nusername = \"me@gmail.com\"\n[agent]\nenabled = {enabled}\nanthropic_cidrs = [{}]\n",
        cidrs.join(", ")
    );
    let cfg = Arc::new(Config::from_toml_str(&cfg).unwrap());
    let (ui_tx, _) = broadcast::channel(8);
    let (imap_tx, rx) = mpsc::channel(64);
    std::mem::forget(rx);
    AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    }
}

pub fn state() -> AppState {
    state_with(true, &["160.79.104.0/21"])
}

/// Echo MCP: answers the grant it was given (proves `bearer` inserted it).
pub fn echo_mcp() -> Router<AppState> {
    Router::new().route(
        "/mcp",
        // Reads the body like a real MCP handler (the body cap bites on read).
        post(
            |Extension(g): Extension<Grant>, _body: axum::body::Bytes| async move {
                axum::Json(serde_json::json!({
                    "grant": g.id,
                    "scopes": g.scopes.iter().map(|s| s.name()).collect::<Vec<_>>(),
                    "ip": g.ip.map(|i| i.to_string()),
                }))
            },
        ),
    )
}

pub fn app(st: &AppState) -> Router {
    super::session_cookie(st);
    web::router_with_mcp(
        st.clone(),
        Some(SECRET.into()),
        Duration::from_secs(30),
        echo_mcp(),
    )
    .unwrap()
}

/// Request builder with a signed proxy header for an Anthropic client IP.
pub fn rq(method: &str, uri: &str) -> axum::http::request::Builder {
    rq_ip(method, uri, ANTHROPIC_IP)
}

/// Request builder with a signed proxy header for `ip` (empty: the proxy sent no client IP).
pub fn rq_ip(method: &str, uri: &str, ip: &str) -> axum::http::request::Builder {
    Request::builder().method(method).uri(uri).header(
        "x-proxy-sig",
        email_server::web::proxy_sig::sign(SECRET, email_server::db::now_unix(), ip, method, uri),
    )
}

pub struct Res {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: String,
}

impl Res {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap_or(serde_json::Value::Null)
    }
    pub fn location(&self) -> Option<&str> {
        self.headers
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
    }
}

pub async fn send(app: &Router, req: Request<Body>) -> Res {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    Res {
        status,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    }
}

/// A client with the claude.ai redirect, net `any`, pairing window open.
pub fn client(st: &AppState, net: &str) -> (ClientRow, String) {
    st.db
        .with_conn(|c| {
            let (row, secret) = clients::create(
                c,
                "Claude",
                &[clients::CLAUDE_AI.to_string()],
                net,
                db::now_unix(),
            )?;
            store::set_connect_until(c, &row.id, db::now_unix() + 600)?;
            Ok((row, secret))
        })
        .unwrap()
}

pub fn passkey(st: &AppState) {
    st.db
        .with_conn(|c| auth::insert_passkey(c, "cred1", &[1, 2, 3], -7, 0, "key", db::now_unix()))
        .unwrap();
}

/// Lets the next token request through the 1/s gate.
pub fn open_gate(st: &AppState) {
    st.db
        .with_conn(|c| {
            c.execute("DELETE FROM auth_kv WHERE key LIKE 'agent_token:%'", [])?;
            Ok(())
        })
        .unwrap();
}

pub fn authorize_url(client_id: &str, extra: &str) -> String {
    format!(
        "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri={}&scope=mail.search%20mail.read&state=st8&code_challenge={}&code_challenge_method=S256&resource={}{extra}",
        email_server::agent::oauth::pct_encode(clients::CLAUDE_AI),
        tokens::s256(VERIFIER),
        email_server::agent::oauth::pct_encode(RES),
    )
}

/// `name=value` of a `Set-Cookie` with this name.
pub fn set_cookie(h: &HeaderMap, name: &str) -> Option<String> {
    h.get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with(&format!("{name}=")))
        .map(|v| v.split(';').next().unwrap().to_string())
}

pub fn hidden_req(html: &str) -> Option<String> {
    let i = html.find("name=\"req\" value=\"")? + 18;
    Some(html[i..i + 64].to_string())
}

/// Query parameter of a URL.
pub fn param(url: &str, name: &str) -> Option<String> {
    let q = url.split_once('?')?.1;
    email_server::agent::oauth::parse_form(q)?
        .into_iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v)
}

pub struct Flow {
    pub client: ClientRow,
    pub secret: String,
    pub session: String,
    pub req_cookie: String,
    pub req: String,
}

/// authorize (signed in) + resume: up to the consent page.
pub async fn to_consent(app: &Router, st: &AppState) -> Flow {
    passkey(st);
    let (client, secret) = client(st, "any");
    let session = super::fresh_session_cookie(st);
    let r = send(
        app,
        rq("GET", &authorize_url(&client.id, ""))
            .header(header::COOKIE, &session)
            .header("sec-fetch-site", "cross-site")
            .header("sec-fetch-mode", "navigate")
            .header("sec-fetch-dest", "document")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.body);
    assert_eq!(r.location(), Some("/oauth/resume"));
    let req_cookie = set_cookie(&r.headers, "__Host-agent_req").expect("request cookie");
    let page = send(
        app,
        rq("GET", "/oauth/resume")
            .header(header::COOKIE, format!("{session}; {req_cookie}"))
            .header("sec-fetch-site", "same-origin")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let req = hidden_req(&page.body).expect("req field");
    Flow {
        client,
        secret,
        session,
        req_cookie,
        req,
    }
}

pub async fn consent(app: &Router, f: &Flow, cookie: &str, body: &str) -> Res {
    send(
        app,
        rq("POST", "/oauth/consent")
            .header(header::COOKIE, cookie)
            .header("sec-fetch-site", "same-origin")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(body.replace("{req}", &f.req)))
            .unwrap(),
    )
    .await
}

pub async fn token(app: &Router, st: &AppState, body: &str) -> Res {
    open_gate(st);
    send(
        app,
        rq_ip("POST", "/oauth/token", "")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await
}

pub fn code_body(f: &Flow, code: &str) -> String {
    format!(
        "grant_type=authorization_code&code={code}&redirect_uri={}&code_verifier={VERIFIER}&client_id={}&client_secret={}&resource={}",
        email_server::agent::oauth::pct_encode(clients::CLAUDE_AI),
        f.client.id,
        f.secret,
        email_server::agent::oauth::pct_encode(RES),
    )
}

pub fn refresh_body(f: &Flow, rt: &str) -> String {
    format!(
        "grant_type=refresh_token&refresh_token={rt}&client_id={}&client_secret={}",
        f.client.id, f.secret
    )
}

/// Full flow up to tokens: `(flow, access, refresh)`.
pub async fn connect(app: &Router, st: &AppState) -> (Flow, String, String) {
    let f = to_consent(app, st).await;
    let r = consent(
        app,
        &f,
        &f.session.clone(),
        "req={req}&decision=allow&scope=mail.search&scope=mail.read&life=7",
    )
    .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.body);
    let loc = r.location().unwrap().to_string();
    assert!(loc.starts_with(clients::CLAUDE_AI), "{loc}");
    assert_eq!(param(&loc, "state").as_deref(), Some("st8"));
    assert_eq!(param(&loc, "iss").as_deref(), Some(BASE));
    let code = param(&loc, "code").unwrap();
    let t = token(app, st, &code_body(&f, &code)).await;
    assert_eq!(t.status, StatusCode::OK, "{}", t.body);
    let j = t.json();
    (
        f,
        j["access_token"].as_str().unwrap().to_string(),
        j["refresh_token"].as_str().unwrap().to_string(),
    )
}

/// `POST /mcp` with a bearer token (no Origin), from an Anthropic IP.
pub async fn mcp(app: &Router, token: &str) -> Res {
    send(
        app,
        rq("POST", "/mcp")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap(),
    )
    .await
}

/// Every text value of every table.
pub fn dump_db(st: &AppState) -> String {
    st.db
        .with_conn(|c| {
            let tables: Vec<String> = c
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            let mut out = String::new();
            for t in tables {
                let mut st = c.prepare(&format!("SELECT * FROM \"{t}\""))?;
                let n = st.column_count();
                let mut rows = st.query([])?;
                while let Some(r) = rows.next()? {
                    for i in 0..n {
                        if let Ok(rusqlite::types::ValueRef::Text(b)) = r.get_ref(i) {
                            out.push_str(&String::from_utf8_lossy(b));
                            out.push('\n');
                        }
                    }
                }
            }
            Ok(out)
        })
        .unwrap()
}
