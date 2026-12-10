//! "Create rule from this email": `GET /smart-rules?thread=` candidates, then create + apply.

mod common;
use common::{cookie, router};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::imap_queue::{self, Op};
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::workflow as wf;
use email_server::db::{Container, Db};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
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

fn add(
    st: &AppState,
    id: i64,
    thrid: i64,
    from: &str,
    subject: &str,
    extra: impl FnOnce(&mut NewMessage),
) {
    st.db
        .with_conn(|c| {
            let mut m = NewMessage {
                gm_msgid: id,
                gm_thrid: thrid,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: from.into(),
                from_name: "Shop".into(),
                subject: subject.into(),
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000 + id,
                ..Default::default()
            };
            extra(&mut m);
            upsert_message(c, &m, Container::Feed)?;
            Ok(())
        })
        .unwrap();
}

async fn call(app: &axum::Router, mut req: Request<Body>, json: bool) -> (StatusCode, String) {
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

fn post(uri: &str, body: &str) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn enc(s: &str) -> String {
    email_server::web::templates::url_escape(s)
}

#[tokio::test]
async fn candidates_page_and_404() {
    let (st, _rx) = state();
    add(
        &st,
        1,
        10,
        "news@shop.example.com",
        "Re: Re: Your receipt",
        |m| {
            m.headers
                .insert("list-id".into(), "<l.shop.example.com>".into());
            m.to_addrs = vec!["other@x.com".into(), "me@gmail.com".into()];
        },
    );
    // My reply is newer: facts still come from the other side.
    add(&st, 2, 10, "me@gmail.com", "Re: Your receipt", |_| {});
    add(&st, 3, 30, "gone@x.com", "bye", |_| {});
    st.db
        .with_conn(|c| email_server::db::trash::trash(c, 30).map(|_| ()))
        .unwrap();
    let app = router(st);

    let (code, body) = call(
        &app,
        Request::get("/smart-rules?thread=10")
            .body(Body::empty())
            .unwrap(),
        true,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["thread"], 10);
    assert_eq!(v["sender"], "Shop <news@shop.example.com>");
    let ids: Vec<_> = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "from",
            "domain",
            "subject-is",
            "subject-has",
            "list-id",
            "to"
        ]
    );
    assert_eq!(v["candidates"][0]["checked"], true);
    assert_eq!(v["candidates"][3]["condition"]["value"], "Your receipt");
    assert_eq!(v["candidates"][5]["condition"]["value"], "me@gmail.com");
    assert_eq!(v["actions"][0]["type"], "add_label");

    let (code, html) = call(
        &app,
        Request::get("/smart-rules?thread=10")
            .body(Body::empty())
            .unwrap(),
        false,
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert!(
        html.contains("data-from-mail=") && html.contains("news@shop.example.com"),
        "{html}"
    );
    assert!(
        !html.contains("rule-editor\" data-island=\"rule-editor\" hidden"),
        "{html}"
    );
    let (_, plain) = call(
        &app,
        Request::get("/smart-rules").body(Body::empty()).unwrap(),
        false,
    )
    .await;
    assert!(!plain.contains("data-from-mail") && plain.contains("hidden"));

    for t in [999, 30] {
        let uri = format!("/smart-rules?thread={t}");
        assert_eq!(
            call(&app, Request::get(&uri).body(Body::empty()).unwrap(), true)
                .await
                .0,
            StatusCode::NOT_FOUND
        );
    }
}

#[tokio::test]
async fn create_and_apply_new_label_and_archive() {
    let (st, _rx) = state();
    add(&st, 1, 10, "news@shop.example.com", "Receipt 1", |_| {});
    add(&st, 2, 20, "news@shop.example.com", "Receipt 2", |_| {});
    add(&st, 3, 30, "other@x.com", "Hello", |_| {});
    let app = router(st.clone());

    let (_, body) = call(
        &app,
        Request::get("/smart-rules?thread=10")
            .body(Body::empty())
            .unwrap(),
        true,
    )
    .await;
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    let from = v["candidates"][0]["condition"].clone();
    let cond = serde_json::json!({"match": "all", "conditions": [from]}).to_string();
    let acts = r#"[{"type":"add_label","label":"Receipts"},{"type":"archive"}]"#;
    let (code, body) = call(
        &app,
        post(
            "/smart-rules",
            &format!(
                "name=Receipts&conditions={}&actions={}",
                enc(&cond),
                enc(acts)
            ),
        ),
        true,
    )
    .await;
    assert_eq!(code, StatusCode::CREATED, "{body}");
    let id = serde_json::from_str::<serde_json::Value>(&body).unwrap()["id"]
        .as_i64()
        .unwrap();

    assert!(
        !st.db
            .with_conn(|c| wf::list_labels(c))
            .unwrap()
            .iter()
            .any(|l| l.name == "Receipts")
    );
    let (code, body) = call(&app, post(&format!("/smart-rules/{id}/apply"), ""), true).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let r: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(r["changed"], 2);

    for t in [10, 20] {
        let i = st.db.with_conn(|c| wf::thread_info(c, t)).unwrap().unwrap();
        assert_eq!(i.thread.container, "done");
        assert_eq!(i.labels, vec!["Receipts".to_string()]);
    }
    let i = st
        .db
        .with_conn(|c| wf::thread_info(c, 30))
        .unwrap()
        .unwrap();
    assert_eq!((i.thread.container.as_str(), i.labels.len()), ("feed", 0));
    assert!(
        st.db
            .with_conn(|c| wf::list_labels(c))
            .unwrap()
            .iter()
            .any(|l| l.name == "Receipts")
    );
    let (_, labels) = call(
        &app,
        Request::get("/labels").body(Body::empty()).unwrap(),
        true,
    )
    .await;
    assert!(labels.contains("Receipts"), "{labels}");

    // Gmail mirror: one merged label add over both threads, one archive (remove Inbox + c/feed).
    let rows = st
        .db
        .with_conn(|c| imap_queue::due(c, i64::MAX, 10))
        .unwrap();
    let ops: Vec<&Op> = rows.iter().map(|r| &r.op).collect();
    assert!(
        ops.iter().any(
            |o| matches!(o, Op::Labels { add, uids, .. } if add == &["Receipts"] && uids == &[1, 2])
        ),
        "{ops:?}"
    );
    assert!(ops.iter().any(|o| matches!(o, Op::Labels { remove, uids, .. }
        if remove.contains(&"\\Inbox".to_string()) && remove.contains(&"c/feed".to_string()) && uids == &[1, 2])), "{ops:?}");
    assert!(ops.iter().all(|o| !o.uids().contains(&3)), "{ops:?}");
}

#[tokio::test]
async fn only_sender_is_checked_and_subject_has_uses_the_template() {
    let (st, _rx) = state();
    add(
        &st,
        1,
        10,
        "noreply@builds.example.org",
        "Build #1041 passed for web/app",
        |_| {},
    );
    add(&st, 2, 20, "anna@shop.example", "Re: Your receipt", |_| {});
    let app = router(st);
    let get = |t: i64| {
        Request::get(format!("/smart-rules?thread={t}"))
            .body(Body::empty())
            .unwrap()
    };

    let (_, body) = call(&app, get(10), true).await;
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    let cands = v["candidates"].as_array().unwrap();
    let on: Vec<_> = cands
        .iter()
        .filter(|c| c["checked"] == true)
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(on, ["from"]);
    let has = cands.iter().find(|c| c["id"] == "subject-has").unwrap();
    assert_eq!(has["condition"]["op"], "regex", "{has}");
    assert_eq!(
        has["label"],
        "Subject matches \u{201c}Build \u{2026} passed for \u{2026}\u{201d}"
    );
    let re = regex::RegexBuilder::new(has["condition"]["value"].as_str().unwrap())
        .case_insensitive(true)
        .build()
        .unwrap();
    assert!(re.is_match("Build #1042 passed for web/app"));
    assert!(re.is_match("Re: build #7 passed for api/x"));
    assert!(!re.is_match("Build #1042 failed for web/app"));
    // The suggested label starts empty (the editor shows a placeholder).
    assert_eq!(v["actions"][0]["label"], "");

    // No variable part: the literal subject (prefixes stripped).
    let (_, body) = call(&app, get(20), true).await;
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    let has = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "subject-has")
        .unwrap()
        .clone();
    assert_eq!(has["condition"]["op"], "contains");
    assert_eq!(has["condition"]["value"], "Your receipt");
}

/// The editor's live count (`/smart-rules/dry-run`) and `POST /smart-rules/{id}/apply`
/// run one matcher: same thread set for all / any and `contains` with special characters.
#[tokio::test]
async fn preview_count_equals_apply_set() {
    let (st, _rx) = state();
    let b = "noreply@builds.example.org";
    add(&st, 1, 10, b, "Build #1041 passed for web/app", |_| {});
    add(&st, 2, 20, b, "Build #1042 passed for web/app", |_| {});
    add(&st, 3, 30, b, "Build #1043 passed for web/app", |_| {});
    add(
        &st,
        4,
        40,
        "x@y.example",
        "Fwd: Build #1041 passed for web/app (50%) a_b",
        |_| {},
    );
    add(&st, 5, 50, b, "Build #10410 passed for web/app", |_| {});
    let app = router(st);
    let from = serde_json::json!({"field": "from", "op": "equals", "value": b});
    let subj = |v: &str| serde_json::json!({"field": "subject", "op": "contains", "value": v});
    let cases: Vec<(&str, Vec<serde_json::Value>, Vec<i64>)> = vec![
        (
            "all",
            vec![from.clone(), subj("Build #1041 passed for web/app")],
            vec![10],
        ),
        (
            "any",
            vec![from.clone(), subj("Build #1041 passed for web/app")],
            vec![10, 20, 30, 40, 50],
        ),
        ("all", vec![subj("#1041 ")], vec![10, 40]),
        ("all", vec![subj("(50%) a_b")], vec![40]),
        ("any", vec![subj("(50%)"), subj("#1043")], vec![30, 40]),
        ("all", vec![from.clone()], vec![10, 20, 30, 50]),
    ];
    for (i, (mode, conds, want)) in cases.into_iter().enumerate() {
        let cond = serde_json::json!({"match": mode, "conditions": conds}).to_string();
        let (code, body) = call(
            &app,
            post(
                "/smart-rules/dry-run",
                &format!("conditions={}", enc(&cond)),
            ),
            true,
        )
        .await;
        assert_eq!(code, StatusCode::OK, "{body}");
        let dry: serde_json::Value = serde_json::from_str(&body).unwrap();
        let ids = |v: &serde_json::Value| -> Vec<i64> {
            let mut out: Vec<i64> = v["threads"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_i64().unwrap())
                .collect();
            out.sort_unstable();
            out
        };
        assert_eq!(ids(&dry), want, "case {i} preview");
        assert_eq!(dry["matched"], want.len(), "case {i}");

        let acts = r#"[{"type":"add_label","label":"Builds"}]"#;
        let (code, body) = call(
            &app,
            post(
                "/smart-rules",
                &format!("name=r{i}&conditions={}&actions={}", enc(&cond), enc(acts)),
            ),
            true,
        )
        .await;
        assert_eq!(code, StatusCode::CREATED, "{body}");
        let id = serde_json::from_str::<serde_json::Value>(&body).unwrap()["id"]
            .as_i64()
            .unwrap();
        let (_, body) = call(
            &app,
            post(&format!("/smart-rules/{id}/apply"), "dry_run=0"),
            true,
        )
        .await;
        let applied: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(ids(&applied), want, "case {i} apply");
    }
}
