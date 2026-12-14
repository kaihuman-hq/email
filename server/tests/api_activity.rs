//! Mobile API v2 `GET /activity`: shape, ranges, seeded rule runs / action counters.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::web::api::manage::model::ActivityOut;
use http_body_util::BodyExt;
use serde_json::Value;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";

struct Ctx {
    app: Router,
    state: AppState,
    _rx: mpsc::Receiver<email_server::imap::ImapCommand>,
}

fn ctx() -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, rx) = mpsc::channel(64);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    common::test_device(&state);
    let now = now_unix();
    state
        .db
        .with_conn(|c| {
            // Mail a day ago (yesterday's report, week) and one a few minutes ago.
            for (i, at) in [(1, now - 86_400), (2, now - 86_400 + 60), (3, now - 300)] {
                let m = NewMessage {
                    gm_msgid: i,
                    gm_thrid: i,
                    imap_uid: i as u32,
                    message_id_header: format!("<m{i}@x>"),
                    from_addr: format!("s{i}@x.com"),
                    subject: format!("s{i}"),
                    body_text: "b".into(),
                    labels: vec!["\\Inbox".into()],
                    received_at: at,
                    ..Default::default()
                };
                upsert_message(c, &m, Container::NeedsAnswer)?;
            }
            c.execute(
                "INSERT INTO rule_runs (at, rule_id, rule_name, source, gm_thrid, from_addr, subject, actions)
                 VALUES (?1, 7, 'Bills', 'ingest', 3, 'b@x.com', 'Invoice', '[\"done\",{\"type\":\"add_label\",\"label\":\"Bills\"}]')",
                [now - 100],
            )?;
            c.execute(
                "INSERT INTO action_hours (hour, kind, n) VALUES (?1, 'archived', 4), (?1, 'deleted', 2)",
                [(now - 86_400) / 3600],
            )?;
            Ok(())
        })
        .unwrap();
    Ctx {
        app: router(state.clone()),
        state,
        _rx: rx,
    }
}

async fn get(app: &Router, uri: &str) -> (StatusCode, Value) {
    let r = Request::get(uri)
        .header(header::AUTHORIZATION, common::bearer())
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(r).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

#[tokio::test]
async fn activity_shape_for_the_three_ranges() {
    let c = ctx();
    let mut lens = Vec::new();
    for (range, n) in [("24h", 24), ("7d", 7), ("4w", 28)] {
        let (st, v) = get(&c.app, &format!("/api/v1/activity?tzo=0&range={range}")).await;
        assert_eq!(st, StatusCode::OK, "{v}");
        let a: ActivityOut = serde_json::from_value(v).unwrap();
        assert_eq!(a.heat.days.len(), 371);
        assert_eq!(a.heat.levels.len(), 371);
        assert_eq!(a.heat.first_day.len(), 10);
        assert_eq!(a.heat.days.iter().sum::<i64>(), 3);
        assert_eq!(a.arrivals.len(), n, "{range}");
        assert!(a.arrivals.iter().map(|x| x.1).sum::<i64>() >= 1, "{range}");
        assert_eq!(a.rules.len(), 1);
        let r = &a.rules[0];
        assert_eq!(
            (r.rule_id.as_str(), r.name.as_str(), r.total),
            ("7", "Bills", 1)
        );
        assert_eq!(r.actions, ["done", "add label: Bills"]);
        assert_eq!(r.runs[0].thread, "3");
        assert_eq!(r.runs[0].from, "b@x.com");
        // Reports cover whole days up to yesterday; today's rule run only shows under `rules`.
        assert_eq!(a.report.yesterday.archived, 4);
        assert_eq!(a.report.week.deleted, 2);
        assert_eq!(a.report.yesterday.received, 2);
        lens.push(a.arrivals.len());
    }
    assert_eq!(lens, [24, 7, 28]);
    // Default range is 7d.
    let (_, v) = get(&c.app, "/api/v1/activity").await;
    assert_eq!(v["arrivals"].as_array().unwrap().len(), 7);
}

#[tokio::test]
async fn activity_yesterday_report_and_bad_range() {
    let c = ctx();
    let (_, v) = get(&c.app, "/api/v1/activity?tzo=0&range=7d").await;
    let y = &v["report"]["yesterday"];
    assert!(y["received"].as_i64().unwrap() >= 0);
    assert!(y["top"].is_array());
    assert!(v["report"]["week"].get("compare").is_none());
    let (st, v) = get(&c.app, "/api/v1/activity?range=1y").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"]["code"], "bad_range");
}

#[tokio::test]
async fn activity_guard() {
    let c = ctx();
    common::api_guard(&c.app, &c.state, &[("GET", "/api/v1/activity?range=7d")]).await;
}
