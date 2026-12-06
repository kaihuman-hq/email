//! GitHub export: the client against a mock GitHub API, the routes (auth, origin check,
//! file layout) and the kaihuman sign-in hand-over (state check, refresh).

mod common;
use common::router;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::extract::{Request as AxRequest, State};
use axum::http::{Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db};
use email_server::github::{self, Client, GithubError, base64};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

/// The sign-in session is process-wide: tests that read or write it run one at a time.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Clone, Debug)]
struct Seen {
    method: String,
    uri: String,
    auth: String,
    agent: String,
    body: Value,
}

type Reply = Arc<dyn Fn(&Seen) -> (u16, Value) + Send + Sync>;

#[derive(Clone)]
struct Mock {
    seen: Arc<Mutex<Vec<Seen>>>,
    reply: Reply,
}

async fn handle(State(m): State<Mock>, req: AxRequest) -> Response {
    let mut seen = {
        let h = |n: &str| {
            req.headers()
                .get(n)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string()
        };
        Seen {
            method: req.method().to_string(),
            uri: req.uri().to_string(),
            auth: h("authorization"),
            agent: h("user-agent"),
            body: Value::Null,
        }
    };
    let bytes = req.into_body().collect().await.unwrap().to_bytes();
    seen.body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let (status, body) = (m.reply)(&seen);
    m.seen.lock().unwrap().push(seen);
    (StatusCode::from_u16(status).unwrap(), axum::Json(body)).into_response()
}

/// Start a mock API; returns its base URL and the request log.
async fn mock(
    reply: impl Fn(&Seen) -> (u16, Value) + Send + Sync + 'static,
) -> (String, Arc<Mutex<Vec<Seen>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let m = Mock {
        seen: seen.clone(),
        reply: Arc::new(reply),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, Router::new().fallback(handle).with_state(m))
            .await
            .unwrap();
    });
    (base, seen)
}

/// A repo with no files: contents GET 404, PUT 201.
fn empty_repo(s: &Seen) -> (u16, Value) {
    match s.method.as_str() {
        "PUT" => {
            let path = s.uri.split("/contents/").nth(1).unwrap_or_default();
            (
                201,
                json!({ "content": { "html_url": format!("https://github.test/{path}") } }),
            )
        }
        _ if s.uri.contains("/contents/") => (404, json!({ "message": "Not Found" })),
        _ if s.uri == "/user" => (200, json!({ "login": "octo" })),
        _ if s.uri == "/repos/o/r" => (200, json!({ "default_branch": "trunk" })),
        _ => (404, json!({ "message": "Not Found" })),
    }
}

#[tokio::test]
async fn put_file_creates_without_sha_and_sends_auth() {
    let (base, seen) = mock(empty_repo).await;
    let c = Client::new(&base, "tok-123".into());
    let done = c
        .put_file("o/r", "feature/x", "/notes/a b.md", b"hello", "msg")
        .await
        .unwrap();
    assert_eq!(done.path, "notes/a b.md");
    assert!(!done.updated);
    assert_eq!(done.url, "https://github.test/notes/a%20b.md");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].method, "GET");
    assert_eq!(
        seen[0].uri,
        "/repos/o/r/contents/notes/a%20b.md?ref=feature%2Fx"
    );
    assert_eq!(seen[1].method, "PUT");
    assert_eq!(seen[1].uri, "/repos/o/r/contents/notes/a%20b.md");
    assert_eq!(
        seen[1].body,
        json!({ "message": "msg", "content": base64(b"hello"), "branch": "feature/x" })
    );
    for s in seen.iter() {
        assert_eq!(s.auth, "Bearer tok-123");
        assert!(!s.agent.is_empty(), "GitHub requires a User-Agent");
    }
}

#[tokio::test]
async fn put_file_updates_with_the_existing_sha() {
    let (base, seen) = mock(|s| match s.method.as_str() {
        "GET" => (200, json!({ "sha": "abc123", "type": "file" })),
        _ => (200, json!({ "content": { "html_url": "u" } })),
    })
    .await;
    let done = Client::new(&base, "t".into())
        .put_file("o/r", "main", "a.md", b"x", "m")
        .await
        .unwrap();
    assert!(done.updated);
    assert_eq!(seen.lock().unwrap()[1].body["sha"], "abc123");
}

#[tokio::test]
async fn put_file_refuses_bad_targets_before_any_request() {
    let (base, seen) = mock(empty_repo).await;
    let c = Client::new(&base, "t".into());
    for (repo, branch, path) in [
        ("o/r/x", "main", "a.md"),
        ("o/r", "a..b", "a.md"),
        ("o/r", "main", "../a.md"),
        ("o/r", "main", ""),
    ] {
        let e = c.put_file(repo, branch, path, b"x", "m").await.unwrap_err();
        assert!(
            matches!(e, GithubError::Invalid(_)),
            "{repo} {branch} {path}"
        );
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn errors_map_to_kinds_and_never_echo_the_token() {
    let (base, _) = mock(|s| match s.uri.as_str() {
        "/user" => (401, json!({ "message": "Bad credentials" })),
        u if u.contains("/contents/") && s.method == "PUT" => {
            (403, json!({ "message": "Resource not accessible" }))
        }
        u if u.contains("/contents/") => (200, json!([{ "name": "x" }])),
        _ => (500, json!({ "message": "boom" })),
    })
    .await;
    let c = Client::new(&base, "secret-token".into());
    assert!(matches!(c.login().await, Err(GithubError::Unauthorized)));
    let e = c
        .put_file("o/r", "main", "dir", b"x", "m")
        .await
        .unwrap_err();
    assert!(e.to_string().contains("folder"), "{e}");
    let e = c.branches("o/r").await.unwrap_err();
    assert!(
        e.to_string().contains("boom") && e.to_string().contains("500"),
        "{e}"
    );
    assert!(!e.to_string().contains("secret-token"));
    let e = Client::new("http://127.0.0.1:1", "secret-token".into())
        .login()
        .await
        .unwrap_err();
    assert!(matches!(e, GithubError::Http(_)));
    assert!(!e.to_string().contains("secret-token"));
}

#[tokio::test]
async fn repos_keep_only_pushable_and_branches_list_names() {
    let (base, seen) = mock(|s| {
        if s.uri.starts_with("/user/repos") {
            (
                200,
                json!([
                    { "full_name": "o/notes", "default_branch": "main", "permissions": { "push": true } },
                    { "full_name": "o/readonly", "default_branch": "main", "permissions": { "push": false } },
                ]),
            )
        } else {
            (200, json!([{ "name": "main" }, { "name": "dev" }]))
        }
    })
    .await;
    let c = Client::new(&base, "t".into());
    let repos = c.repos().await.unwrap();
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0].full_name, "o/notes");
    assert_eq!(c.branches("o/notes").await.unwrap(), ["main", "dev"]);
    assert_eq!(
        seen.lock().unwrap()[1].uri,
        "/repos/o/notes/branches?per_page=100"
    );
}

// ---- routes ----

fn app(api_base: &str, extra: &str) -> (Router, AppState) {
    // `PATH` stands in for both secrets: always set, never printed.
    let cfg = format!(
        "[server]\nauth_token_env = \"PATH\"\nbase_url = \"https://mail.test\"\n[gmail]\nusername = \"me@gmail.com\"\n[github]\napi_base = \"{api_base}\"\npath = \"emails\"\n{extra}"
    );
    let cfg = Arc::new(Config::from_toml_str(&cfg).unwrap());
    let (ui_tx, _) = broadcast::channel(8);
    let (imap_tx, _rx) = mpsc::channel(8);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    (router(state.clone()), state)
}

fn add(state: &AppState, id: i64, subject: &str, body: &str) {
    state
        .db
        .with_conn(|c| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: "a@x.com".into(),
                to_addrs: vec!["me@gmail.com".into()],
                subject: subject.into(),
                body_text: body.into(),
                received_at: 1_700_000_000 + id,
                ..Default::default()
            };
            upsert_message(c, &m, Container::Feed)?;
            Ok(())
        })
        .unwrap();
}

fn session_cookie() -> String {
    let hex: String = std::env::var("PATH")
        .unwrap()
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("mail_session={hex}")
}

struct Res {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Vec<u8>,
}

impl Res {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }
}

async fn call(app: &Router, mut req: Request<Body>, cookies: &str) -> Res {
    if !cookies.is_empty() {
        req.headers_mut()
            .insert(header::COOKIE, cookies.parse().unwrap());
    }
    let res = app.clone().oneshot(req).await.unwrap();
    Res {
        status: res.status(),
        headers: res.headers().clone(),
        body: res.into_body().collect().await.unwrap().to_bytes().to_vec(),
    }
}

fn post(uri: &str, body: &str) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn export_needs_the_app_session_and_same_origin() {
    let _g = SERIAL.lock().await;
    github::clear_session();
    let (base, seen) = mock(empty_repo).await;
    let (app, st) = app(&base, "token_env = \"PATH\"\n");
    add(&st, 1, "Hello", "body");
    let body = "ids=1&repo=o/r&branch=main";
    let r = call(&app, post("/export/github", body), "").await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    let mut req = post("/export/github", body);
    req.headers_mut()
        .insert("sec-fetch-site", "cross-site".parse().unwrap());
    req.headers_mut()
        .insert(header::ORIGIN, "https://app.kaihuman.test".parse().unwrap());
    let r = call(&app, req, &session_cookie()).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert!(seen.lock().unwrap().is_empty());
    let mut req = post("/export/github", body);
    req.headers_mut()
        .insert(header::ORIGIN, "https://mail.test".parse().unwrap());
    let r = call(&app, req, &session_cookie()).await;
    assert_eq!(r.status, StatusCode::OK);
}

#[tokio::test]
async fn export_files_commits_one_markdown_file_per_thread() {
    let _g = SERIAL.lock().await;
    github::clear_session();
    let (base, seen) = mock(empty_repo).await;
    let (app, st) = app(&base, "token_env = \"PATH\"\n");
    add(&st, 1, "Hello World", "first body");
    add(&st, 2, "Invoice", "second body");
    // Empty branch = the repository's default; unknown id 9 is skipped.
    let r = call(
        &app,
        post("/export/github", "ids=1,2,9&repo=o/r&path=/mail/2026/"),
        &session_cookie(),
    )
    .await;
    assert_eq!(
        r.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&r.body)
    );
    let v = r.json();
    assert_eq!(v["branch"], "trunk");
    assert_eq!(v["files"][0]["path"], "mail/2026/hello-world-1.md");
    assert_eq!(v["files"][1]["path"], "mail/2026/invoice-2.md");
    let seen = seen.lock().unwrap();
    let puts: Vec<&Seen> = seen.iter().filter(|s| s.method == "PUT").collect();
    assert_eq!(puts.len(), 2);
    assert_eq!(
        puts[0].uri,
        "/repos/o/r/contents/mail/2026/hello-world-1.md"
    );
    assert_eq!(puts[0].body["branch"], "trunk");
    assert_eq!(puts[0].body["message"], "Export 2 email conversations");
    assert!(puts[0].auth.starts_with("Bearer "));
}

#[tokio::test]
async fn export_combined_commits_a_single_named_file() {
    let _g = SERIAL.lock().await;
    github::clear_session();
    let (base, seen) = mock(empty_repo).await;
    let (app, st) = app(&base, "token_env = \"PATH\"\n");
    add(&st, 1, "One", "alpha");
    add(&st, 2, "Two", "beta");
    let r = call(
        &app,
        post(
            "/export/github",
            "ids=1,2&repo=o/r&branch=main&path=&format=combined&name=digest&message=My+msg",
        ),
        &session_cookie(),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    let seen = seen.lock().unwrap();
    let puts: Vec<&Seen> = seen.iter().filter(|s| s.method == "PUT").collect();
    assert_eq!(puts.len(), 1);
    assert_eq!(puts[0].uri, "/repos/o/r/contents/digest.md");
    assert_eq!(puts[0].body["message"], "My msg");
    let want = base64(b"alpha");
    let content = puts[0].body["content"].as_str().unwrap();
    assert!(content.len() > want.len());
}

#[tokio::test]
async fn export_validates_input_and_reports_not_connected() {
    let _g = SERIAL.lock().await;
    github::clear_session();
    let (base, seen) = mock(empty_repo).await;
    let (app, st) = app(&base, "token_env = \"PATH\"\n");
    add(&st, 1, "One", "alpha");
    for body in [
        "ids=&repo=o/r",
        "ids=x&repo=o/r",
        "ids=1&repo=nope",
        "ids=1&repo=o/r&path=../x",
        "ids=1&repo=o/r&format=tar",
        "ids=1&repo=o/r&format=combined&name=a/b",
    ] {
        let r = call(&app, post("/export/github", body), &session_cookie()).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{body}");
        assert!(r.json()["error"].is_string());
    }
    let many: Vec<String> = (1..=51).map(|i| i.to_string()).collect();
    let r = call(
        &app,
        post(
            "/export/github",
            &format!("ids={}&repo=o/r", many.join(",")),
        ),
        &session_cookie(),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert!(seen.lock().unwrap().iter().all(|s| s.method != "PUT"));

    // No token anywhere: 409, and status says how to connect.
    let (app, _) = self::app(
        &base,
        "token_env = \"\"\nlogin_url = \"https://auth.test/login?client=mail\"\n",
    );
    let r = call(
        &app,
        post("/export/github", "ids=1&repo=o/r"),
        &session_cookie(),
    )
    .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    let v = call(&app, get("/github/status"), &session_cookie())
        .await
        .json();
    assert_eq!(v["connected"], false);
    assert_eq!(v["can_sign_in"], true);
    assert_eq!(v["path"], "emails");
}

#[tokio::test]
async fn sign_in_stores_the_token_only_when_the_state_matches() {
    let _g = SERIAL.lock().await;
    github::clear_session();
    let (base, seen) = mock(empty_repo).await;
    let (app, _) = app(
        &base,
        "token_env = \"\"\nlogin_url = \"https://auth.test/login?client=mail\"\n",
    );
    let auth = session_cookie();

    let r = call(&app, post("/github/login", ""), &auth).await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    let location = r.headers[header::LOCATION].to_str().unwrap().to_string();
    let state = location
        .strip_prefix("https://auth.test/login?client=mail&state=")
        .unwrap()
        .to_string();
    assert_eq!(state.len(), 32);
    assert!(
        !r.headers.contains_key(header::SET_COOKIE),
        "state stays on the server"
    );

    // No app session: refused before the handler. Wrong state: nothing stored, and the
    // pending sign-in is used up (even a planted cookie cannot help).
    let good = format!("state={state}&access_token=evil");
    let r = call(&app, post("/github/callback", &good), "").await;
    assert_eq!(r.headers[header::LOCATION], "/login");
    for (body, cookies) in [
        (
            "state=attacker&access_token=evil".to_string(),
            format!("{auth}; gh_oauth_state=attacker"),
        ),
        (good.clone(), auth.clone()),
    ] {
        let r = call(&app, post("/github/callback", &body), &cookies).await;
        assert_eq!(r.headers[header::LOCATION], "/?github=failed");
        let v = call(&app, get("/github/status"), &auth).await.json();
        assert_eq!(v["connected"], false);
    }
    // The token is never accepted in a URL.
    let r = call(&app, get(&format!("/github/callback?{good}")), &auth).await;
    assert_eq!(r.status, StatusCode::METHOD_NOT_ALLOWED);

    let r = call(&app, post("/github/login", ""), &auth).await;
    let state = r.headers[header::LOCATION]
        .to_str()
        .unwrap()
        .rsplit('=')
        .next()
        .unwrap()
        .to_string();
    let body = format!("state={state}&access_token=gho_abc&refresh_token=ghr_x&expires_in=28800");
    let r = call(&app, post("/github/callback", &body), &auth).await;
    assert_eq!(r.headers[header::LOCATION], "/?github=connected");
    assert_eq!(r.headers[header::CACHE_CONTROL], "no-store");
    let r = call(&app, get("/github/status"), &auth).await;
    let v = r.json();
    assert_eq!(v["connected"], true);
    assert_eq!(v["source"], "kaihuman");
    assert_eq!(v["login"], "octo");
    assert!(
        !String::from_utf8_lossy(&r.body).contains("gho_abc"),
        "token never reaches the browser"
    );
    assert_eq!(seen.lock().unwrap().last().unwrap().auth, "Bearer gho_abc");

    let r = call(&app, post("/github/logout", ""), &auth).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    let v = call(&app, get("/github/status"), &auth).await.json();
    assert_eq!(v["connected"], false);
}

#[tokio::test]
async fn expired_sign_in_token_is_refreshed_through_the_worker() {
    let _g = SERIAL.lock().await;
    github::clear_session();
    let (base, seen) = mock(|s| match s.uri.as_str() {
        "/refresh" if s.body["refresh_token"] == "ghr_old" => (
            200,
            json!({ "access_token": "gho_new", "refresh_token": "ghr_new", "expires_in": 28800 }),
        ),
        "/refresh" if s.body["refresh_token"] == "ghr_down" => {
            (502, json!({ "error": "github_unavailable" }))
        }
        "/refresh" => (401, json!({ "error": "bad_refresh_token" })),
        _ => (200, json!({ "login": "octo" })),
    })
    .await;
    let cfg: Config = Config::from_toml_str(&format!(
        "[gmail]\nusername = \"me@gmail.com\"\n[github]\ntoken_env = \"\"\nrefresh_url = \"{base}/refresh\"\n"
    ))
    .unwrap();
    github::set_session(github::Session::new(
        "gho_old".into(),
        Some("ghr_old".into()),
        Some(0),
    ));
    let (token, src) = github::token(&cfg.github).await.unwrap();
    assert_eq!(token, "gho_new");
    assert_eq!(src, github::Source::Kaihuman);
    assert_eq!(seen.lock().unwrap().len(), 1);
    // Fresh now: no second refresh.
    assert_eq!(github::token(&cfg.github).await.unwrap().0, "gho_new");
    assert_eq!(seen.lock().unwrap().len(), 1);
    // Worker trouble: no token now, but the session survives for a later try.
    github::set_session(github::Session::new(
        "gho_y".into(),
        Some("ghr_down".into()),
        Some(0),
    ));
    assert!(github::token(&cfg.github).await.is_none());
    assert_eq!(seen.lock().unwrap().len(), 2);
    assert!(github::token(&cfg.github).await.is_none());
    assert_eq!(seen.lock().unwrap().len(), 3, "still tries: session kept");
    // A late 401 for an old token does not end a newer session.
    github::clear_session_if("gho_other");
    assert!(github::token(&cfg.github).await.is_none());
    assert_eq!(seen.lock().unwrap().len(), 4);
    // A rejected refresh token ends the session.
    github::set_session(github::Session::new(
        "gho_x".into(),
        Some("ghr_bad".into()),
        Some(0),
    ));
    assert!(github::token(&cfg.github).await.is_none());
    assert!(github::token(&cfg.github).await.is_none());
    assert_eq!(
        seen.lock().unwrap().len(),
        5,
        "rejected once, then no session"
    );
    github::clear_session();
}
