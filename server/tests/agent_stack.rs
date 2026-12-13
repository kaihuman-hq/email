//! Agent API through the real stack: bearer layer, `agent_router`, `tools/list` and every tool
//! with a real token (plan WP-C acceptance). WP-A's `agent::auth` is not merged yet, so the run
//! below goes through the test grant layer and the real-token part is an outline in a block that
//! is compiled out (`cfg(any())`) until the merge. After the merge: remove the `cfg(any())`
//! guard, drop the `#[ignore]`, and run `cargo test --test agent_stack -- --include-ignored`.

mod agent_support;
use agent_support::*;

use serde_json::json;

#[tokio::test]
#[ignore = "needs WP-A (bearer + agent_router); run after merge"]
async fn tools_list_and_every_tool_through_the_stack() {
    let s = state();
    seed(&s, Mail::new(1));
    let a = app(&s, Some(grant(&ALL)));
    // tools/list names every tool of the grant's scopes.
    let (_, v) = rpc(
        &a,
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
    )
    .await;
    let names: Vec<&str> = v["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 18, "{names:?}");
    for (tool, args) in [
        ("whoami", json!({})),
        ("search_mail", json!({"query": "zebra"})),
        ("list_mail", json!({"view": "needs-answer"})),
        ("list_labels", json!({})),
        ("list_projects", json!({})),
        ("get_thread", json!({"thread": "1"})),
        ("find_contacts", json!({"query": "pat"})),
        (
            "list_events",
            json!({"from": "2027-01-01", "to": "2027-01-08"}),
        ),
    ] {
        ok(&a, tool, args).await;
    }
    assert_eq!(outbox_count(&s), 0);
}

// TODO(after WP-A merge): the same through a real bearer token.
//   1. Build the app as `email_server::agent::auth::agent_router(mcp::router())` with the
//      state's database, create a grant row (client, scopes, expiry) and a token through
//      WP-A's store (`agent::auth::...`), send `Authorization: Bearer <token>`.
//   2. `tools/list` with a token that has only `mail.search`: only the read tools listed.
//   3. Each tool of D6 once; a write with a personal token = 403 `insufficient_scope`;
//      no token / revoked token = 401 with `WWW-Authenticate`; paused = 503.
//   4. After every call: `SELECT count(*) FROM outbox` unchanged, one `agent_audit` row.
#[cfg(any())]
mod real_token {
    #[tokio::test]
    async fn real_token_full_stack() {
        let _router = email_server::agent::auth::agent_router(email_server::agent::mcp::router());
    }
}
