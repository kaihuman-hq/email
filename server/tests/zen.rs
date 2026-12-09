//! Zen mode across containers (`GET /zen`).

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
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
    // Keep the receiver alive: handlers may queue Gmail commands.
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

fn add(state: &AppState, id: i64, c: Container) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: format!("s{id}@x.com"),
                subject: format!("zebra subject {id}"),
                body_text: "hello zebra".into(),
                received_at: 1_700_000_000 + id,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

async fn get(app: &Router, uri: &str) -> (StatusCode, String) {
    let req = Request::get(uri)
        .header(header::COOKIE, common::cookie())
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn zen_lists_everything_but_done() {
    let (app, state) = ctx();
    add(&state, 1, Container::Screener);
    add(&state, 2, Container::NeedsAnswer);
    add(&state, 3, Container::Waiting);
    add(&state, 4, Container::Feed);
    add(&state, 5, Container::PaperTrail);
    add(&state, 6, Container::Done);
    let (st, h) = get(&app, "/zen").await;
    assert_eq!(st, StatusCode::OK);
    for id in 1..=5 {
        assert!(h.contains(&format!("zebra subject {id}")), "{id}: {h}");
        assert_eq!(
            h.matches(&format!(r#"data-thrid="{id}""#)).count(),
            1,
            "deduped {id}"
        );
    }
    assert!(!h.contains("zebra subject 6"), "Done is left out");
    // One group per non-empty container, in workflow order; rows keep their own container.
    let order: Vec<usize> = ["screener", "needs-answer", "waiting", "feed", "paper-trail"]
        .iter()
        .map(|c| h.find(&format!(r#"data-zen-group="{c}""#)).expect(c))
        .collect();
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?}");
    assert!(h.contains(r#"data-container="feed""#));
    assert!(h.contains(r#"id="threads""#) && h.contains("data-zen-all"));
    assert_eq!(
        h.matches("class=\"stack\"").count(),
        0,
        "zen rows are not stacked"
    );
}

#[tokio::test]
async fn zen_skips_empty_groups() {
    let (app, state) = ctx();
    add(&state, 2, Container::NeedsAnswer);
    let (_, h) = get(&app, "/zen").await;
    assert!(h.contains(r#"data-zen-group="needs-answer""#));
    assert!(!h.contains(r#"data-zen-group="feed""#));
    let (app, _) = ctx();
    let (st, h) = get(&app, "/zen").await;
    assert_eq!(st, StatusCode::OK);
    assert!(h.contains("data-zen-all") && !h.contains("data-zen-group"));
}

#[tokio::test]
async fn zen_pages_30_rows_per_group_with_a_tail() {
    let (app, state) = ctx();
    for id in 1..=40 {
        add(&state, id, Container::Feed);
    }
    add(&state, 100, Container::Waiting);
    let (_, h) = get(&app, "/zen").await;
    assert_eq!(h.matches("data-thrid=").count(), 31, "30 feed + 1 waiting");
    assert_eq!(
        h.matches("li class=\"more").count(),
        1,
        "only feed has more"
    );
    assert!(
        h.contains(r#"hx-get="/zen?c=feed&amp;after="#) && h.contains("&amp;n=30\""),
        "{h}"
    );
    // The tail page: the remaining 10 rows, no group head, no further tail.
    let (st, p) = get(&app, "/zen?c=feed&offset=30").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(p.matches("data-thrid=").count(), 10);
    assert!(!p.contains("zen-group") && !p.contains("class=\"more"));
    assert!(p.contains(r#"data-thrid="1""#), "oldest on the tail page");
    // Done is never paged into zen.
    assert_eq!(
        get(&app, "/zen?c=done&offset=0").await.0,
        StatusCode::BAD_REQUEST
    );
}
