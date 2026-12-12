//! Rule run log: `GET /rules/runs` (HTML + JSON, filters).

mod common;
use common::{cookie, router};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::rule_runs;
use email_server::db::{Db, now_unix};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::workflow::smart::Action;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";

fn state() -> (AppState, mpsc::Receiver<email_server::imap::ImapCommand>) {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, rx) = mpsc::channel(64);
    let st = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    (st, rx)
}

async fn get(app: &axum::Router, uri: &str, json: bool) -> (StatusCode, String) {
    let mut req = Request::get(uri).body(Body::empty()).unwrap();
    req.headers_mut()
        .insert(header::COOKIE, cookie().parse().unwrap());
    if json {
        req.headers_mut()
            .insert(header::ACCEPT, "application/json".parse().unwrap());
    }
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

#[tokio::test]
async fn runs_page_filters_by_rule_and_window() {
    let (st, _rx) = state();
    let now = now_unix();
    st.db
        .with_conn(|c| {
            for (id, name) in [(1, "News"), (2, "Bills")] {
                c.execute(
                    "INSERT INTO smart_rules (id, name, enabled, position, conditions_json, actions_json, created_at, updated_at)
                     VALUES (?1, ?2, 1, ?1, '{}', '[]', 0, 0)",
                    rusqlite::params![id, name],
                )?;
            }
            let a = [Action::Archive];
            rule_runs::insert(c, now - 60, 1, "ingest", 1, Some(1), "a@x.example", "Hello <b>", &a)?;
            rule_runs::insert(c, now - 120, 2, "apply", 2, None, "b@x.example", "Invoice", &a)?;
            rule_runs::insert(c, now - 5 * 86_400, 1, "ingest", 3, Some(3), "c@x.example", "Old", &a)?;
            Ok(())
        })
        .unwrap();
    let app = router(st);

    let (code, html) = get(&app, "/rules/runs", false).await;
    assert_eq!(code, StatusCode::OK);
    assert!(
        html.contains("Invoice") && html.contains("Hello &lt;b&gt;"),
        "{html}"
    );
    assert!(!html.contains("Old"), "default window is 24 h");

    let (_, j) = get(&app, "/rules/runs?days=7&rule=1", true).await;
    let v: serde_json::Value = serde_json::from_str(&j).unwrap();
    assert_eq!(v["total"], 2);
    assert_eq!(v["runs"].as_array().unwrap().len(), 2);
    assert_eq!(v["by_rule"][0]["rule_name"], "News");
    assert_eq!(v["runs"][0]["subject"], "Hello <b>");

    let (_, j) = get(&app, "/rules/runs?days=14&limit=1&offset=1", true).await;
    let v: serde_json::Value = serde_json::from_str(&j).unwrap();
    assert_eq!(v["total"], 3);
    assert_eq!(v["runs"].as_array().unwrap().len(), 1);

    let (code, _) = get(&app, "/rules/runs?days=x", false).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
}
