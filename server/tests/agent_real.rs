//! WP-C through the real stack: `router_with_mcp(.., mcp::router())`, a real personal token,
//! the bearer layer, the proxy header and the audit table.

mod common;
use axum::body::Body;
use axum::http::{StatusCode, header};
use common::agent::*;
use email_server::agent::{contract::Scope, mcp, tokens};
use email_server::db;

fn real_app(st: &email_server::web::AppState) -> axum::Router {
    email_server::web::router_with_mcp(
        st.clone(),
        Some(SECRET.into()),
        std::time::Duration::from_secs(30),
        mcp::router(),
    )
    .unwrap()
}

fn token(st: &email_server::web::AppState, scopes: &[Scope]) -> String {
    st.db
        .with_conn(|c| {
            Ok(
                tokens::create_personal(
                    c,
                    "t",
                    scopes,
                    "cidr:160.79.104.10/32",
                    1,
                    db::now_unix(),
                )?
                .unwrap()
                .1,
            )
        })
        .unwrap()
}

async fn call(app: &axum::Router, tok: &str, body: serde_json::Value) -> Res {
    send(
        app,
        rq("POST", "/mcp")
            .header(header::AUTHORIZATION, format!("Bearer {tok}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await
}

fn count(st: &email_server::web::AppState, sql: &'static str) -> i64 {
    st.db
        .with_conn(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
        .unwrap()
}

#[tokio::test]
async fn real_token_tools_drafts_and_no_send_path() {
    let st = state();
    let app = real_app(&st);
    let tok = token(
        &st,
        &[Scope::MailSearch, Scope::MailRead, Scope::DraftsWrite],
    );
    let outbox0 = count(&st, "SELECT count(*) FROM outbox");
    let r = call(
        &app,
        &tok,
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let names: Vec<String> = r.json()["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.contains(&"search_mail".into()) && !names.contains(&"move_thread".into()));
    // whoami + a search + a draft.
    for (id, name, args) in [
        (2, "whoami", serde_json::json!({})),
        (3, "search_mail", serde_json::json!({"query": "hello"})),
        (
            4,
            "save_draft",
            serde_json::json!({"idem":"key-0001","to":["a@example.org"],"subject":"s","body":"b"}),
        ),
    ] {
        let r = call(&app, &tok, serde_json::json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}})).await;
        assert_eq!(r.status, StatusCode::OK, "{name}: {}", r.body);
        assert_ne!(r.json()["result"]["isError"], true, "{name}: {}", r.body);
    }
    // A personal token never reaches organize / send tools.
    let r = call(&app, &tok, serde_json::json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"move_thread","arguments":{"idem":"key-0002","threads":["1"],"to":"feed"}}})).await;
    assert!(
        r.status == StatusCode::FORBIDDEN || r.json()["result"]["isError"] == true,
        "{}",
        r.body
    );
    assert_eq!(count(&st, "SELECT count(*) FROM outbox"), outbox0);
    assert!(
        count(
            &st,
            "SELECT count(*) FROM agent_audit WHERE event = 'save_draft'"
        ) >= 1
    );
    // No credential: 401.
    let r = send(&app, rq("POST", "/mcp").body(Body::from("{}")).unwrap()).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    // The draft is invisible to the gmail mirror until the owner adopts it.
    let due = st
        .db
        .with_conn(|c| {
            Ok(email_server::db::gmail_drafts::due(c, db::now_unix() + 10_000, 0)?.len())
        })
        .unwrap();
    assert_eq!(due, 0);
}
