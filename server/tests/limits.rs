//! Request limits (round 3, D11): timeout (SSE exempt), body cap on `/login`, fixed `/` shell.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use email_server::config::Config;
use email_server::db::Db;
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, router_with_limits};
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn state() -> AppState {
    let cfg = Arc::new(
        Config::from_toml_str(
            "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n",
        )
        .unwrap(),
    );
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

fn cookie() -> String {
    let hex: String = std::env::var("PATH")
        .unwrap()
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("mail_session={hex}")
}

fn app(timeout: Duration) -> axum::Router {
    router_with_limits(state(), None, timeout)
}

fn login(body: Body, len: Option<usize>) -> Request<Body> {
    let mut b = Request::post("/login")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("sec-fetch-site", "same-origin");
    if let Some(n) = len {
        b = b.header("content-length", n.to_string());
    }
    b.body(body).unwrap()
}

#[tokio::test]
async fn slow_body_times_out() {
    let (tx, rx) = mpsc::channel::<Result<Vec<u8>, std::io::Error>>(1);
    let body = Body::from_stream(tokio_stream_like(rx));
    let res = app(Duration::from_millis(150))
        .oneshot(login(body, None))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::REQUEST_TIMEOUT);
    drop(tx);
}

fn tokio_stream_like(
    mut rx: mpsc::Receiver<Result<Vec<u8>, std::io::Error>>,
) -> impl futures::Stream<Item = Result<Vec<u8>, std::io::Error>> {
    futures::stream::poll_fn(move |cx| rx.poll_recv(cx))
}

#[tokio::test]
async fn oversize_login_body_is_413() {
    let big = "token=".to_string() + &"a".repeat(17 * 1024);
    let n = big.len();
    let res = app(Duration::from_secs(30))
        .oneshot(login(Body::from(big), Some(n)))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);
    // Without a Content-Length (chunked) the cap still applies while reading.
    let big = "token=".to_string() + &"a".repeat(17 * 1024);
    let res = app(Duration::from_secs(30))
        .oneshot(login(
            Body::from_stream(futures::stream::iter([Ok::<_, std::io::Error>(big)])),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn events_outlive_the_timeout() {
    let res = app(Duration::from_millis(100))
        .oneshot(
            Request::get("/events")
                .header("cookie", cookie())
                .header("sec-fetch-site", "same-origin")
                .header("sec-fetch-mode", "cors")
                .header("sec-fetch-dest", "empty")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let mut body = res.into_body();
    tokio::time::sleep(Duration::from_millis(400)).await;
    // Still open: the first frame (hello) is readable after the timeout has passed.
    let frame = tokio::time::timeout(Duration::from_secs(2), body.frame()).await;
    assert!(matches!(frame, Ok(Some(Ok(_)))), "stream ended: {frame:?}");
}

#[tokio::test]
async fn shell_and_healthz_are_fixed() {
    let s = state();
    s.db.with_conn(|c| {
        c.execute(
            "INSERT INTO threads (gm_thrid, container) VALUES (1, 'screener')",
            [],
        )?;
        Ok(())
    })
    .ok();
    let empty = router_with_limits(state(), None, Duration::from_secs(30));
    let full = router_with_limits(s, None, Duration::from_secs(30));
    let get = |a: axum::Router| async move {
        let r = a
            .oneshot(
                Request::get("/")
                    .header("sec-fetch-site", "none")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let st = r.status();
        (st, r.into_body().collect().await.unwrap().to_bytes())
    };
    let (a, b) = (get(empty.clone()).await, get(full).await);
    assert_eq!(a, b);
    let r = empty
        .oneshot(Request::get("/healthz").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(r.into_body().collect().await.unwrap().to_bytes(), "ok");
}
