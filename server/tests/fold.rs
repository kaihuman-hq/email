//! v20 WP-D: message fold in the reader.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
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

fn thread(state: &AppState, n: i64, unread: &[i64]) {
    state
        .db
        .with_conn(|conn| {
            for i in 1..=n {
                let m = NewMessage {
                    gm_msgid: 100 + i,
                    gm_thrid: 7,
                    imap_uid: i as u32,
                    message_id_header: format!("<m{i}@x>"),
                    from_addr: "a@x.com".into(),
                    subject: "long thread".into(),
                    body_text: format!("body number {i}"),
                    body_html_clean: Some(format!("<p>html body {i}</p>")),
                    is_read: !unread.contains(&i),
                    received_at: 1_700_000_000 + i * 60,
                    ..Default::default()
                };
                upsert_message(conn, &m, Container::NeedsAnswer)?;
            }
            Ok(())
        })
        .unwrap();
}

async fn view(app: &Router) -> String {
    let req = Request::get("/threads/7")
        .header(header::COOKIE, common::cookie())
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    String::from_utf8_lossy(&res.into_body().collect().await.unwrap().to_bytes()).into_owned()
}

fn msg_items(h: &str) -> Vec<&str> {
    h.split("<li class=\"message").skip(1).collect()
}

#[tokio::test]
async fn long_thread_folds_read_messages_except_last() {
    let (app, state) = ctx();
    thread(&state, 12, &[]);
    let h = view(&app).await;
    let items = msg_items(&h);
    assert_eq!(items.len(), 12);
    let folded: Vec<bool> = items
        .iter()
        .map(|i| i.split('>').next().unwrap().contains("folded"))
        .collect();
    assert_eq!(folded.iter().filter(|f| **f).count(), 11);
    assert!(!folded[11], "last stays open");
}

#[tokio::test]
async fn unread_never_folds_and_short_threads_do_not_fold() {
    let (app, state) = ctx();
    thread(&state, 6, &[3]);
    let h = view(&app).await;
    let items = msg_items(&h);
    let f = |i: usize| items[i].split('>').next().unwrap().contains("folded");
    assert!(!f(2), "unread message stays open");
    assert!(
        f(0) && f(1) && f(3) && f(4) && !f(5),
        "{:?}",
        (0..6).map(f).collect::<Vec<_>>()
    );

    let (app, state) = ctx();
    thread(&state, 3, &[]);
    let h = view(&app).await;
    assert!(!h.contains("folded"), "under 4 messages nothing folds");
}

#[tokio::test]
async fn folded_markup_has_no_srcdoc_and_a_line() {
    let (app, state) = ctx();
    thread(&state, 5, &[]);
    let h = view(&app).await;
    let items = msg_items(&h);
    let first = items[0];
    assert!(
        !first.contains(" srcdoc=") && first.contains("data-srcdoc="),
        "{first}"
    );
    assert!(first.contains("body number 1"), "one-line snippet");
    assert!(items[4].contains(" srcdoc="), "open message keeps srcdoc");
}
