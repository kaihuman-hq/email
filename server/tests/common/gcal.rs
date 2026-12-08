//! In-process mock of Google (token, revoke, Calendar events) and an app wired to it.
//! Secrets: `PATH` stands in for the client id / secret / token key (always set, never printed).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use email_server::calendar::seal;
use email_server::config::Config;
use email_server::db::Db;
use email_server::db::calendar::{self as dbc, Account};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

pub const TOKEN: &str = "tok-secret-xyz";
pub const REFRESH: &str = "refresh-SECRET-abc";
/// 2026-12-01 and 2027-01-01 00:00 UTC.
pub const DEC: (i64, i64) = (1_796_083_200, 1_798_761_600);

#[derive(Clone, Debug)]
pub struct Seen {
    pub method: String,
    pub path: String,
    pub query: String,
    pub if_match: Option<String>,
    pub auth: String,
    pub body: String,
}

#[derive(Default)]
pub struct Mock {
    pub events: Mutex<Vec<Value>>,
    pub seen: Mutex<Vec<Seen>>,
    pub list_calls: AtomicUsize,
    pub fail_list: AtomicBool,
    pub counter: AtomicUsize,
    /// `scope` the token endpoint grants on a code exchange.
    pub grant_scope: Mutex<String>,
}

impl Mock {
    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
    pub fn last(&self, method: &str) -> Seen {
        self.seen()
            .into_iter()
            .rev()
            .find(|s| s.method == method)
            .expect("request seen")
    }
    pub fn lists(&self) -> usize {
        self.list_calls.load(Ordering::SeqCst)
    }
}

pub fn ev(id: &str, summary: &str, start: &str, end: &str) -> Value {
    json!({
        "id": id, "etag": format!("\"e-{id}\""), "status": "confirmed", "summary": summary,
        "iCalUID": format!("{id}@google.com"),
        "start": {"dateTime": start, "timeZone": "Europe/Berlin"},
        "end": {"dateTime": end, "timeZone": "Europe/Berlin"},
        "organizer": {"email": "me@gmail.com", "self": true}
    })
}

fn with_offset(v: &mut Value) {
    for k in ["start", "end"] {
        if let Some(dt) = v[k]["dateTime"].as_str().filter(|d| d.len() == 19) {
            v[k]["dateTime"] = json!(format!("{dt}+01:00"));
        }
    }
}

fn fail(status: StatusCode) -> Response {
    (status, "SECRET-UPSTREAM-TEXT tok-secret-xyz").into_response()
}

async fn handle(State(m): State<Arc<Mock>>, req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes).to_string();
    let path = parts.uri.path().to_string();
    m.seen.lock().unwrap().push(Seen {
        method: parts.method.to_string(),
        path: path.clone(),
        query: parts.uri.query().unwrap_or("").to_string(),
        if_match: parts
            .headers
            .get("if-match")
            .map(|v| v.to_str().unwrap().to_string()),
        auth: parts
            .headers
            .get(header::AUTHORIZATION)
            .map(|v| v.to_str().unwrap().to_string())
            .unwrap_or_default(),
        body: text.clone(),
    });
    if path == "/token" {
        let mut v = json!({"access_token": TOKEN, "expires_in": 3600});
        if text.contains("grant_type=authorization_code") {
            v["refresh_token"] = json!(REFRESH);
            v["scope"] = json!(m.grant_scope.lock().unwrap().clone());
        }
        return axum::Json(v).into_response();
    }
    if path == "/revoke" {
        return StatusCode::OK.into_response();
    }
    let Some(rest) = path.strip_prefix("/calendars/primary/events") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let id = rest.trim_start_matches('/');
    let mut evs = m.events.lock().unwrap();
    let pos = evs.iter().position(|e| e["id"] == id);
    let precondition = |e: &Value| {
        parts
            .headers
            .get("if-match")
            .is_some_and(|h| h.to_str().unwrap() != e["etag"].as_str().unwrap())
    };
    let gone = (
        StatusCode::PRECONDITION_FAILED,
        axum::Json(
            json!({"error":{"errors":[{"reason":"conditionNotMet"}],"status":"FAILED_PRECONDITION"}}),
        ),
    );
    match (&parts.method, id.is_empty(), pos) {
        (&Method::GET, true, _) => {
            m.list_calls.fetch_add(1, Ordering::SeqCst);
            if m.fail_list.load(Ordering::SeqCst) {
                return fail(StatusCode::INTERNAL_SERVER_ERROR);
            }
            axum::Json(json!({"items": *evs})).into_response()
        }
        (&Method::GET, false, Some(i)) => axum::Json(evs[i].clone()).into_response(),
        (&Method::POST, true, _) => {
            let n = m.counter.fetch_add(1, Ordering::SeqCst) + 1;
            let mut e = ev(
                &format!("new{n}"),
                "",
                "2026-12-20T10:00:00",
                "2026-12-20T11:00:00",
            );
            if let (Some(o), Ok(Value::Object(b))) =
                (e.as_object_mut(), serde_json::from_str(&text))
            {
                o.extend(b);
            }
            with_offset(&mut e);
            evs.push(e.clone());
            axum::Json(e).into_response()
        }
        (&Method::PATCH, false, Some(i)) => {
            if precondition(&evs[i]) {
                return gone.into_response();
            }
            let n = m.counter.fetch_add(1, Ordering::SeqCst) + 1;
            if let Ok(Value::Object(b)) = serde_json::from_str(&text) {
                evs[i].as_object_mut().unwrap().extend(b);
            }
            evs[i]["etag"] = json!(format!("\"p{n}\""));
            with_offset(&mut evs[i]);
            axum::Json(evs[i].clone()).into_response()
        }
        (&Method::DELETE, false, Some(i)) => {
            if precondition(&evs[i]) {
                return gone.into_response();
            }
            evs.remove(i);
            StatusCode::NO_CONTENT.into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn mock() -> (String, Arc<Mock>) {
    let m = Arc::new(Mock::default());
    let app = Router::new().fallback(handle).with_state(m.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (format!("http://{addr}"), m)
}

/// The app with `[calendar]` pointed at `base`; `refresh_env` names the legacy token env.
pub fn app_with(base: &str, refresh_env: &str) -> (Router, AppState) {
    let cfg = format!(
        "[server]\nauth_token_env = \"PATH\"\nbase_url = \"https://mail.test\"\n[gmail]\nusername = \"me@gmail.com\"\n\
         [calendar]\nenabled = true\nclient_id_env = \"PATH\"\nclient_secret_env = \"PATH\"\ntoken_key_env = \"PATH\"\n\
         refresh_token_env = \"{refresh_env}\"\nical_url_env = \"UNSET_CAL_ICAL_TEST\"\n\
         token_url = \"{base}/token\"\napi_base = \"{base}\"\nauth_url = \"https://accounts.test/auth\"\n\
         revoke_url = \"{base}/revoke\"\npublic_origin = \"https://mail.test\"\n"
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
    (super::router(state.clone()), state)
}

/// Not connected, no legacy token, no feed.
pub fn app(base: &str) -> (Router, AppState) {
    app_with(base, "UNSET_CAL_REFRESH_TEST")
}

/// Store a connected account (refresh token sealed under the `PATH` key).
pub fn connect(state: &AppState) {
    let key = std::env::var("PATH").unwrap();
    let (nonce, token) = seal::seal(&key, REFRESH.as_bytes());
    state
        .db
        .with_conn(|c| {
            dbc::account_put(
                c,
                &Account {
                    email: "me@gmail.com".into(),
                    token,
                    nonce,
                    scope: email_server::calendar::oauth::SCOPE.into(),
                    tz: "Europe/Berlin".into(),
                    connected_at: 1,
                },
            )
        })
        .unwrap();
}

pub struct Reply {
    pub status: StatusCode,
    pub json: Value,
    pub text: String,
    pub location: Option<String>,
}

pub async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    cookie: &str,
    body: Option<Value>,
) -> Reply {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, cookie);
    let body = match body {
        Some(v) => {
            b = b.header(header::CONTENT_TYPE, "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let r = app.clone().oneshot(b.body(body).unwrap()).await.unwrap();
    let status = r.status();
    let location = r
        .headers()
        .get(header::LOCATION)
        .map(|v| v.to_str().unwrap().to_string());
    let bytes = r.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes).to_string();
    Reply {
        status,
        json: serde_json::from_str(&text).unwrap_or(Value::Null),
        text,
        location,
    }
}

pub fn events_uri() -> String {
    format!("/calendar/events?from={}&to={}", DEC.0, DEC.1)
}
