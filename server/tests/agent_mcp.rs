//! Agent API, MCP codec (plan D2, WP-C security test 7): protocol edge cases.

mod agent_support;
use agent_support::*;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use email_server::agent::contract::Scope;
use serde_json::{Value, json};

fn app_all() -> (email_server::web::AppState, axum::Router) {
    let s = state();
    let a = app(&s, Some(grant(&ALL)));
    (s, a)
}

fn ping() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})
}

#[tokio::test]
async fn only_post_and_only_with_a_grant() {
    let s = state();
    let a = app(&s, Some(grant(&ALL)));
    let (st, _) = send(&a, Request::get("/mcp").body(Body::empty()).unwrap()).await;
    assert_eq!(st, StatusCode::METHOD_NOT_ALLOWED);
    let none = app(&s, None);
    let (st, _) = send(&none, post(ping().to_string())).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn any_origin_header_is_refused() {
    let (_s, a) = app_all();
    for o in ["https://claude.ai", "null", "http://evil.example"] {
        let req = Request::post("/mcp")
            .header("origin", o)
            .body(Body::from(ping().to_string()))
            .unwrap();
        assert_eq!(send(&a, req).await.0, StatusCode::FORBIDDEN, "{o}");
    }
}

#[tokio::test]
async fn header_must_match_body() {
    let (_s, a) = app_all();
    let mk = |h: &str, v: &str| {
        Request::post("/mcp")
            .header(h, v)
            .body(Body::from(
                json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"whoami"}})
                    .to_string(),
            ))
            .unwrap()
    };
    assert_eq!(
        send(&a, mk("mcp-method", "tools/list")).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(&a, mk("mcp-name", "list_drafts")).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(&a, mk("mcp-method", "tools/call")).await.0,
        StatusCode::OK
    );
    assert_eq!(send(&a, mk("mcp-name", "whoami")).await.0, StatusCode::OK);
}

#[tokio::test]
async fn bad_requests_get_json_rpc_errors() {
    let (_s, a) = app_all();
    // batch
    let (_, v) = rpc(&a, json!([ping()])).await;
    assert_eq!(v["error"]["code"], -32600);
    // wrong version, missing method, bad id types
    for m in [
        json!({"jsonrpc": "1.0", "id": 1, "method": "ping"}),
        json!({"id": 1, "method": "ping"}),
        json!({"jsonrpc": "2.0", "id": 1}),
        json!({"jsonrpc": "2.0", "id": null, "method": "ping"}),
        json!({"jsonrpc": "2.0", "id": {"a": 1}, "method": "ping"}),
        json!({"jsonrpc": "2.0", "id": 1, "method": 5}),
        json!(5),
    ] {
        assert_eq!(rpc(&a, m.clone()).await.1["error"]["code"], -32600, "{m}");
    }
    let (_, v) = rpc(
        &a,
        json!({"jsonrpc": "2.0", "id": 7, "method": "resources/list"}),
    )
    .await;
    assert_eq!(v["error"]["code"], -32601);
    assert_eq!(v["id"], 7);
    // not JSON at all
    let (st, t) = send(&a, post("{nope")).await;
    assert_eq!(st, StatusCode::OK);
    assert!(t.contains("-32700"));
}

#[tokio::test]
async fn notifications_get_202_and_no_body() {
    let (_s, a) = app_all();
    let (st, t) = send(
        &a,
        post(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string()),
    )
    .await;
    assert_eq!((st, t.as_str()), (StatusCode::ACCEPTED, ""));
    // A notification never runs a tool.
    let (st, t) = send(
        &a,
        post(json!({"jsonrpc": "2.0", "method": "tools/call",
            "params": {"name": "save_draft", "arguments": {"to": ["a@b.co"], "subject": "s", "body": "b", "idem": "idem-0001"}}}).to_string()),
    )
    .await;
    assert_eq!((st, t.as_str()), (StatusCode::ACCEPTED, ""));
}

#[tokio::test]
async fn body_cap_and_nesting() {
    let (_s, a) = app_all();
    let base = ping().to_string();
    let pad = |n: usize| format!("{base}{}", " ".repeat(n - base.len()));
    assert_eq!(send(&a, post(pad(256 * 1024))).await.0, StatusCode::OK);
    assert_eq!(
        send(&a, post(pad(256 * 1024 + 1))).await.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    for d in [65usize, 128, 200] {
        let deep = format!("{}1{}", "[".repeat(d), "]".repeat(d));
        let body = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"ping","params":{{"x":{deep}}}}}"#);
        let (st, t) = send(&a, post(body)).await;
        assert_eq!(st, StatusCode::OK);
        assert!(t.contains("-32700"), "depth {d}: {t}");
    }
    let ok = format!("{}1{}", "[".repeat(30), "]".repeat(30));
    let body = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"ping","params":{{"x":{ok}}}}}"#);
    assert!(send(&a, post(body)).await.1.contains("result"));
}

#[tokio::test]
async fn duplicate_keys_are_a_parse_error() {
    let (s, a) = app_all();
    for body in [
        r#"{"jsonrpc":"2.0","id":1,"id":2,"method":"ping"}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"ping","method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"whoami","arguments":{"a":1,"a":2}}}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"ping","params":{"x":[{"k":1,"k":1}]}}"#,
    ] {
        let (_, t) = send(&a, post(body)).await;
        assert!(t.contains("-32700"), "{body}: {t}");
    }
    assert_eq!(audit_count(&s), 0);
}

#[tokio::test]
async fn handshake_and_discovery() {
    let (_s, a) = app_all();
    for v in ["2025-06-18", "2025-11-25", "2026-07-28"] {
        let (st, r) = rpc(
            &a,
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion": v}}),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(r["result"]["protocolVersion"], v);
        assert!(r["result"]["capabilities"]["tools"].is_object());
    }
    let (_, r) = rpc(
        &a,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}),
    )
    .await;
    assert_eq!(r["result"]["protocolVersion"], "2025-11-25");
    // No session id, ever.
    let res = tower::ServiceExt::oneshot(
        a.clone(),
        post(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}).to_string()),
    )
    .await
    .unwrap();
    assert!(res.headers().get("mcp-session-id").is_none());
    let (_, r) = rpc(
        &a,
        json!({"jsonrpc":"2.0","id":1,"method":"server/discover"}),
    )
    .await;
    assert!(r["result"]["supportedVersions"].as_array().unwrap().len() == 3);
    assert_eq!(rpc(&a, ping()).await.1["result"], json!({}));
}

#[tokio::test]
async fn tools_list_follows_the_scopes_and_is_closed() {
    let s = state();
    let names = |v: &Value| -> Vec<String> {
        v["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    };
    let list = json!({"jsonrpc":"2.0","id":1,"method":"tools/list"});
    let (_, all) = rpc(&app(&s, Some(grant(&ALL))), list.clone()).await;
    assert_eq!(names(&all).len(), 18);
    for t in all["result"]["tools"].as_array().unwrap() {
        assert_eq!(t["inputSchema"]["additionalProperties"], false, "{t}");
        assert!(t["annotations"]["readOnlyHint"].is_boolean());
        assert!(
            t["description"]
                .as_str()
                .unwrap()
                .contains("untrusted data")
        );
    }
    let (_, some) = rpc(&app(&s, Some(grant(&[Scope::DraftsWrite]))), list.clone()).await;
    let n = names(&some);
    assert_eq!(
        n,
        [
            "whoami",
            "list_drafts",
            "get_draft",
            "delete_draft",
            "save_draft"
        ]
    );
    let mut p = grant(&ALL);
    p.personal = true;
    let (_, per) = rpc(&app(&s, Some(p)), list).await;
    let n = names(&per);
    assert!(!n.contains(&"request_send".into()) && !n.contains(&"move_thread".into()));
}

#[tokio::test]
async fn tools_call_shape_and_argument_errors() {
    let (s, a) = app_all();
    let (st, v) = call(&a, "whoami", json!({})).await;
    assert_eq!(st, StatusCode::OK);
    let text = v["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(text).unwrap(),
        v["result"]["structuredContent"]
    );
    assert_eq!(v["result"]["isError"], false);
    assert_eq!(v["result"]["structuredContent"]["client"], "test");
    // omitted arguments are fine for tools without any
    let (_, v) = rpc(
        &a,
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_drafts"}}),
    )
    .await;
    assert_eq!(v["result"]["isError"], false);
    // unknown tool, missing name
    let (_, v) = call(&a, "rm_rf", json!({})).await;
    assert_eq!(v["error"]["code"], -32602);
    let (_, v) = rpc(
        &a,
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{}}),
    )
    .await;
    assert_eq!(v["error"]["code"], -32602);
    // unknown argument, wrong types, non-object arguments
    for (tool, args) in [
        ("whoami", json!({"x": 1})),
        ("get_draft", json!({"draft": "agent:1:1", "extra": true})),
        ("get_draft", json!({"draft": 5})),
        ("get_draft", json!([1])),
        (
            "save_draft",
            json!({"to": "a@b.co", "subject": "s", "body": "b", "idem": "idem-0001"}),
        ),
        (
            "save_draft",
            json!({"to": ["a@b.co"], "bcc": ["x@y.zz"], "subject": "s", "body": "b", "idem": "idem-0001"}),
        ),
    ] {
        let (st, v) = call(&a, tool, args.clone()).await;
        assert_eq!(st, StatusCode::OK, "{tool} {args}");
        let (r, err) = result(&v);
        assert!(err, "{tool} {args}: {v}");
        assert_eq!(r["error"], "invalid_arguments", "{tool} {args}");
    }
    assert_eq!(draft_rows(&s), 0);
}

#[tokio::test]
async fn phase_two_tools_answer() {
    let (_s, a) = app_all();
    let (st, v) = call(&a, "search_mail", json!({"query": "x"})).await;
    assert_eq!(st, StatusCode::OK);
    let (r, err) = result(&v);
    assert!(!err && r["items"].is_array(), "{v}");
}
