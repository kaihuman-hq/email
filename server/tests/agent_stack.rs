//! Agent API through the real stack: bearer layer, `agent_router`, `tools/list` and every tool
//! with a grant-injecting layer. The real-token run is `tests/agent_real.rs`.

mod agent_support;
use agent_support::*;

use serde_json::json;

#[tokio::test]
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
