//! Mobile API v2 `/api/v1/rules*`, `/sender-rules`, `/senders/category`.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::rules::{RuleAction, upsert_rule};
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use serde_json::{Value, json};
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

fn add(st: &AppState, id: i64, thrid: i64, from: &str, subject: &str) {
    st.db
        .with_conn(|c| {
            let m = NewMessage {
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
            upsert_message(c, &m, Container::Feed)?;
            Ok(())
        })
        .unwrap();
}

async fn call(app: &Router, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let r = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, common::bearer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(r).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

fn body(name: &str, conditions: Value) -> Value {
    json!({"name": name, "enabled": true, "conditions": conditions,
           "actions": [{"type": "add_label", "label": "Builds"}]})
}

fn cond(mode: &str, c: Vec<Value>) -> Value {
    json!({"match": mode, "conditions": c})
}

#[tokio::test]
async fn crud_state_position_and_bad_rule() {
    let (st, _rx) = state();
    let app = router(st);
    let c = cond(
        "all",
        vec![json!({"field":"from","op":"equals","value":"a@x.com"})],
    );
    let (code, a) = call(&app, "POST", "/api/v1/rules", body("A", c.clone())).await;
    assert_eq!(code, StatusCode::CREATED, "{a}");
    assert_eq!(a["name"], "A");
    assert_eq!(a["enabled"], true);
    assert!(a["id"].is_string());
    let (_, b) = call(&app, "POST", "/api/v1/rules", body("B", c.clone())).await;
    let (code, list) = call(&app, "GET", "/api/v1/rules", Value::Null).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(list["smart"].as_array().unwrap().len(), 2);
    assert_eq!(list["sender_total"], 0);
    assert_eq!(list["smart"][0]["actions"][0]["type"], "add_label");

    // Update.
    let id = a["id"].as_str().unwrap();
    let (code, u) = call(
        &app,
        "PUT",
        &format!("/api/v1/rules/{id}"),
        body("A2", c.clone()),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{u}");
    assert_eq!(u["name"], "A2");

    // Bad rule: validator text.
    let (code, e) = call(&app, "POST", "/api/v1/rules", body("  ", c.clone())).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert_eq!(e["error"]["code"], "bad_rule");
    assert_eq!(e["error"]["message"], "a rule needs a name");
    let empty = body("X", cond("all", vec![]));
    let (code, e) = call(&app, "PUT", &format!("/api/v1/rules/{id}"), empty).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert_eq!(e["error"]["code"], "bad_rule");
    assert!(!e["error"]["message"].as_str().unwrap().is_empty());

    // State: disable, then move to position 2.
    let (code, s) = call(
        &app,
        "POST",
        &format!("/api/v1/rules/{id}/state"),
        json!({"enabled": false, "position": 2}),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{s}");
    assert_eq!(s["enabled"], false);
    assert_eq!(s["position"], 2);
    let (_, list) = call(&app, "GET", "/api/v1/rules", Value::Null).await;
    assert_eq!(list["smart"][0]["id"], b["id"]);
    assert_eq!(list["smart"][1]["id"], a["id"]);
    let (code, _) = call(
        &app,
        "POST",
        "/api/v1/rules/999/state",
        json!({"enabled": true}),
    )
    .await;
    assert_eq!(code, StatusCode::NOT_FOUND);

    // Delete.
    let (code, _) = call(&app, "DELETE", &format!("/api/v1/rules/{id}"), Value::Null).await;
    assert_eq!(code, StatusCode::NO_CONTENT);
    let (code, e) = call(&app, "DELETE", &format!("/api/v1/rules/{id}"), Value::Null).await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    assert_eq!(e["error"]["code"], "not_found");
    let (code, _) = call(&app, "PUT", "/api/v1/rules/999", body("Z", c)).await;
    assert_eq!(code, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn preview_equals_apply_set() {
    let (st, _rx) = state();
    let b = "noreply@builds.example.org";
    add(&st, 1, 10, b, "Build #1041 passed for web/app");
    add(&st, 2, 20, b, "Build #1042 passed for web/app");
    add(&st, 3, 30, b, "Build #1043 passed for web/app");
    add(
        &st,
        4,
        40,
        "x@y.example",
        "Fwd: Build #1041 passed for web/app (50%) a_b",
    );
    add(&st, 5, 50, b, "Build #10410 passed for web/app");
    let app = router(st);
    let from = json!({"field": "from", "op": "equals", "value": b});
    let subj = |v: &str| json!({"field": "subject", "op": "contains", "value": v});
    let cases: Vec<(&str, Vec<Value>, Vec<&str>)> = vec![
        (
            "all",
            vec![from.clone(), subj("Build #1041 passed for web/app")],
            vec!["10"],
        ),
        (
            "any",
            vec![from.clone(), subj("Build #1041 passed for web/app")],
            vec!["10", "20", "30", "40", "50"],
        ),
        ("all", vec![subj("#1041 ")], vec!["10", "40"]),
        ("all", vec![subj("(50%) a_b")], vec!["40"]),
        ("any", vec![subj("(50%)"), subj("#1043")], vec!["30", "40"]),
        ("all", vec![from.clone()], vec!["10", "20", "30", "50"]),
    ];
    for (i, (mode, conds, want)) in cases.into_iter().enumerate() {
        let c = cond(mode, conds);
        let sorted = |v: &Value| -> Vec<String> {
            let mut o: Vec<String> = v["threads"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_str().unwrap().to_string())
                .collect();
            o.sort();
            o
        };
        let mut want: Vec<String> = want.into_iter().map(String::from).collect();
        want.sort();
        let (code, p) = call(
            &app,
            "POST",
            "/api/v1/rules/preview",
            json!({"conditions": c}),
        )
        .await;
        assert_eq!(code, StatusCode::OK, "{p}");
        assert_eq!(sorted(&p), want, "case {i} preview");
        assert_eq!(p["n"], want.len(), "case {i}");
        let (_, r) = call(&app, "POST", "/api/v1/rules", body(&format!("r{i}"), c)).await;
        let id = r["id"].as_str().unwrap();
        let (code, ap) = call(
            &app,
            "POST",
            &format!("/api/v1/rules/{id}/apply"),
            Value::Null,
        )
        .await;
        assert_eq!(code, StatusCode::OK, "{ap}");
        assert_eq!(sorted(&ap), want, "case {i} apply");
        assert_eq!(ap["n"], p["n"]);
    }
    let (code, e) = call(
        &app,
        "POST",
        "/api/v1/rules/preview",
        json!({"conditions": cond("all", vec![])}),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert_eq!(e["error"]["code"], "bad_rule");
    let (code, _) = call(&app, "POST", "/api/v1/rules/999/apply", Value::Null).await;
    assert_eq!(code, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn from_thread_offers_candidates_with_only_the_sender_checked() {
    let (st, _rx) = state();
    add(
        &st,
        1,
        10,
        "noreply@builds.example.org",
        "Build #1041 passed for web/app",
    );
    let app = router(st);
    let (code, v) = call(&app, "GET", "/api/v1/rules/from-thread/10", Value::Null).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(v["facts"]["from_addr"], "noreply@builds.example.org");
    assert_eq!(v["name"], "Shop");
    let cands = v["candidates"].as_array().unwrap();
    let checked: Vec<_> = cands.iter().filter(|c| c["checked"] == true).collect();
    assert_eq!(checked.len(), 1, "{v}");
    assert_eq!(checked[0]["condition"]["field"], "from");
    assert_eq!(
        checked[0]["condition"]["value"],
        "noreply@builds.example.org"
    );
    assert!(cands.len() > 1);
    let (code, e) = call(&app, "GET", "/api/v1/rules/from-thread/404", Value::Null).await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    assert_eq!(e["error"]["code"], "not_found");
}

#[tokio::test]
async fn sender_rules_page_and_filter() {
    let (st, _rx) = state();
    add(&st, 1, 1, "a@x.com", "s");
    add(&st, 2, 2, "b@x.com", "s");
    st.db
        .with_conn(|c| {
            for i in 0..55 {
                upsert_rule(
                    c,
                    &format!("p{i:02}@z.com"),
                    RuleAction::Allow,
                    Container::Feed,
                )?;
            }
            upsert_rule(c, "@x.com", RuleAction::Block, Container::Done)?;
            Ok(())
        })
        .unwrap();
    let app = router(st);
    let (code, p1) = call(&app, "GET", "/api/v1/sender-rules", Value::Null).await;
    assert_eq!(code, StatusCode::OK, "{p1}");
    let items = p1["items"].as_array().unwrap();
    assert_eq!(items.len(), 50);
    assert_eq!(items[0]["addr"], "@x.com");
    assert_eq!(items[0]["decision"], "block");
    assert_eq!(items[0]["n"], 2);
    assert!(items[0].get("target").is_none());
    assert_eq!(items[1]["target"], "feed");
    let next = p1["next"].as_str().unwrap().to_string();
    let (_, p2) = call(
        &app,
        "GET",
        &format!("/api/v1/sender-rules?after={next}"),
        Value::Null,
    )
    .await;
    assert_eq!(p2["items"].as_array().unwrap().len(), 6);
    assert!(p2["next"].is_null(), "last page: next = null");
    let (_, p3) = call(&app, "GET", "/api/v1/sender-rules?q=x.com", Value::Null).await;
    assert_eq!(p3["items"].as_array().unwrap().len(), 1);
    let (_, l) = call(&app, "GET", "/api/v1/rules", Value::Null).await;
    assert_eq!(l["sender_total"], 56);
}

#[tokio::test]
async fn category_set_clear_and_domain() {
    let (st, _rx) = state();
    add(&st, 1, 1, "a@shop.example", "s");
    let app = router(st);
    let put = |b: Value| call(&app, "PUT", "/api/v1/senders/category", b);
    let get = |q: &str| {
        let path = format!("/api/v1/senders/category?addr={q}");
        let app = &app;
        async move { call(app, "GET", &path, Value::Null).await }
    };
    let (code, v) = get("a%40shop.example").await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_ne!(v["source"], "manual", "{v}");
    let (code, v) = put(json!({"addr": "a@shop.example", "category": "shopping"})).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(v, json!({"category": "shopping", "source": "manual"}));
    // The sender sheet reads the current category (case of the address does not matter).
    let (code, v) = get("A%40Shop.example").await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(v, json!({"category": "shopping", "source": "manual"}));
    let (code, _) = get("").await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    let (_, v) =
        put(json!({"addr": "a@shop.example", "category": "finance", "domain": true})).await;
    // The address choice beats the domain choice.
    assert_eq!(v["category"], "shopping");
    let (_, v) = put(json!({"addr": "a@shop.example", "category": null})).await;
    assert_eq!(v, json!({"category": "finance", "source": "manual"}));
    let (_, v) = put(json!({"addr": "a@shop.example", "category": null, "domain": true})).await;
    assert_eq!(
        v["source"].as_str().map(|s| s != "manual"),
        Some(true),
        "{v}"
    );
    let (code, e) = put(json!({"addr": "a@shop.example", "category": "nope"})).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert!(e["error"]["code"].is_string());
    let (code, _) =
        put(json!({"addr": "a@gmail.com", "category": "finance", "domain": true})).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    let (code, _) = put(json!({"addr": "", "category": "finance"})).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    // `clear` is the web form's keyword, not a category id.
    let (code, _) = put(json!({"addr": "a@shop.example", "category": "clear"})).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn guard_over_all_rule_and_sender_paths() {
    let (st, _rx) = state();
    let app = router(st.clone());
    common::api_guard(
        &app,
        &st,
        &[
            ("GET", "/api/v1/rules"),
            ("POST", "/api/v1/rules"),
            ("PUT", "/api/v1/rules/1"),
            ("DELETE", "/api/v1/rules/1"),
            ("POST", "/api/v1/rules/1/state"),
            ("POST", "/api/v1/rules/preview"),
            ("POST", "/api/v1/rules/1/apply"),
            ("GET", "/api/v1/rules/from-thread/1"),
            ("GET", "/api/v1/sender-rules"),
            ("PUT", "/api/v1/senders/category"),
            ("GET", "/api/v1/senders/category?addr=a%40b.example"),
        ],
    )
    .await;
}
