//! Export routes: auth, headers, zip validity, combined Markdown, CSV, id cap.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db};
use email_server::export::zip::crc32;
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
"#;

fn app() -> (Router, AppState) {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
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

fn add(state: &AppState, id: i64, thrid: i64, from: &str, subject: &str, body: &str) {
    state
        .db
        .with_conn(|c| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: thrid,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: from.into(),
                from_name: "=Evil, \"Name\"".into(),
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

fn cookie() -> String {
    let hex: String = std::env::var("PATH")
        .unwrap()
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("mail_session={hex}")
}

async fn call(
    app: &Router,
    mut req: Request<Body>,
    auth: bool,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    if auth {
        req.headers_mut()
            .insert(header::COOKIE, cookie().parse().unwrap());
    }
    let res = app.clone().oneshot(req).await.unwrap();
    let (st, h) = (res.status(), res.headers().clone());
    (
        st,
        h,
        res.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
}

fn post(body: &str) -> Request<Body> {
    Request::post("/export/threads")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

fn le(b: &[u8], i: usize, n: usize) -> usize {
    b[i..i + n]
        .iter()
        .rev()
        .fold(0, |a, &x| (a << 8) | x as usize)
}

/// (name, data) of every entry, read through the central directory, CRC-checked.
fn unzip(b: &[u8]) -> Vec<(String, Vec<u8>)> {
    let eocd = b.len() - 22;
    assert_eq!(le(b, eocd, 4), 0x0605_4b50);
    let (n, mut p) = (le(b, eocd + 10, 2), le(b, eocd + 16, 4));
    let mut out = Vec::new();
    for _ in 0..n {
        assert_eq!(le(b, p, 4), 0x0201_4b50);
        let (crc, sz, nl, off) = (
            le(b, p + 16, 4),
            le(b, p + 24, 4),
            le(b, p + 28, 2),
            le(b, p + 42, 4),
        );
        let name = String::from_utf8(b[p + 46..p + 46 + nl].to_vec()).unwrap();
        let start = off + 30 + le(b, off + 26, 2) + le(b, off + 28, 2);
        let data = b[start..start + sz].to_vec();
        assert_eq!(crc32(&data) as usize, crc, "{name}");
        out.push((name, data));
        p += 46 + nl;
    }
    out
}

#[tokio::test]
async fn requires_auth() {
    let (app, _) = app();
    for req in [
        get("/export/contacts.csv"),
        get("/export/threads?view=needs-action"),
        post("ids=1"),
    ] {
        let (st, ..) = call(&app, req, false).await;
        assert_ne!(st, StatusCode::OK);
        assert!(
            st.is_redirection() || st == StatusCode::UNAUTHORIZED,
            "{st}"
        );
    }
}

#[tokio::test]
async fn zip_and_combined_downloads() {
    let (app, st) = app();
    add(&st, 1, 10, "ann@x.com", "Plan / Q3", "first body");
    add(&st, 2, 10, "bob@x.com", "Plan / Q3", "second body");
    add(&st, 3, 11, "ann@x.com", "Plan / Q3", "other");
    let (s, h, body) = call(&app, post("ids=10,11,10,999&format=zip"), true).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "application/zip");
    assert!(
        h[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );
    let files = unzip(&body);
    let names: Vec<_> = files.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(names, ["plan-q3-10.md", "plan-q3-11.md"]);
    let t = String::from_utf8(files[0].1.clone()).unwrap();
    assert!(
        t.starts_with("# Plan / Q3\n") && t.contains("first body") && t.contains("second body")
    );

    let (s, h, body) = call(&app, post("ids=10,11&format=combined"), true).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        h[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/markdown")
    );
    let t = String::from_utf8(body).unwrap();
    assert_eq!(t.matches("\n---\n").count(), 1);
    assert_eq!(t.matches("# Plan / Q3").count(), 2);

    let (s, _, body) = call(
        &app,
        get("/export/threads?view=container:feed&format=combined"),
        true,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(String::from_utf8(body).unwrap().contains("other"));
    let (s, ..) = call(&app, get("/export/threads?view=container:nope"), true).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn bodies_are_fenced_and_subject_escaped() {
    let (app, st) = app();
    add(
        &st,
        20,
        30,
        "ann@x.com",
        "*Hi* [x](http://e.example) <b>",
        "```\n# Fake\n```\n---\n[link](javascript:x)",
    );
    let (s, _, body) = call(&app, post("ids=30&format=combined"), true).await;
    assert_eq!(s, StatusCode::OK);
    let t = String::from_utf8(body).unwrap();
    assert!(
        t.starts_with("# \\*Hi\\* \\[x\\]\\(http://e.example\\) \\<b\\>\n"),
        "{t}"
    );
    assert!(
        t.contains("\n````\n```\n# Fake\n```\n---\n[link](javascript:x)\n````\n"),
        "{t}"
    );
}

#[tokio::test]
async fn rejects_bad_input_and_over_cap() {
    let (app, _) = app();
    let ids: Vec<String> = (1..=501).map(|i| i.to_string()).collect();
    let (s, _, b) = call(&app, post(&format!("ids={}", ids.join(","))), true).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&b).contains("too many threads"));
    assert_eq!(
        call(&app, post("ids=x"), true).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, post("ids="), true).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, post("ids=1&format=rar"), true).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn contacts_csv() {
    let (app, st) = app();
    add(&st, 1, 10, "ann@x.com", "s", "b");
    add(&st, 2, 11, "me@gmail.com", "s", "b");
    let (s, h, body) = call(&app, get("/export/contacts.csv?kind=senders"), true).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        h[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/csv")
    );
    assert!(
        h[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("contacts-senders.csv")
    );
    assert_eq!(
        String::from_utf8(body).unwrap(),
        "address,name,count,last_date\r\nann@x.com,\"'=Evil, \"\"Name\"\"\",1,2023-11-14\r\n"
    );
    let (s, ..) = call(&app, get("/export/contacts.csv?kind=zzz"), true).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}
