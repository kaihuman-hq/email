//! Agent API, scope matrix, limits, audit (plan WP-C security tests 1, 3, 10).

mod agent_support;
use agent_support::*;

use axum::http::StatusCode;
use email_server::agent::contract::Scope;
use email_server::agent::ops::SPECS;
use serde_json::{Value, json};

/// Arguments that pass argument parsing of `tool`.
fn args_for(tool: &str) -> Value {
    match tool {
        "get_draft" | "delete_draft" | "request_send" => json!({"draft": "agent:1:1"}),
        "save_draft" => json!({"to": ["a@b.co"], "subject": "s", "body": "b"}),
        _ => json!({}),
    }
}

fn with_idem(mut v: Value, n: usize) -> Value {
    v["idem"] = json!(format!("idem-{n:04}"));
    v
}

#[tokio::test]
async fn scope_matrix() {
    let s = state();
    let mut calls = 0;
    for (i, spec) in SPECS.iter().enumerate() {
        let Some(need) = spec.scope else { continue };
        // Every scope set that lacks `need` is refused: 403, scope named, nothing written.
        let without: Vec<Scope> = ALL.iter().copied().filter(|s| *s != need).collect();
        for set in [without, vec![], vec![Scope::MailSearch]] {
            if set.contains(&need) {
                continue;
            }
            let a = app(&s, Some(grant(&set)));
            let args = with_idem(args_for(spec.name), i);
            let (st, v) = call(&a, spec.name, args).await;
            calls += 1;
            assert_eq!(st, StatusCode::FORBIDDEN, "{}", spec.name);
            let (r, err) = result(&v);
            assert!(err);
            assert_eq!(r["error"], "insufficient_scope");
            assert_eq!(r["scope"], need.name());
        }
        // With the scope the call is not refused (it may still be an argument or phase-2 error).
        let a = app(&s, Some(grant(&[need])));
        let (st, v) = call(&a, spec.name, with_idem(args_for(spec.name), i)).await;
        calls += 1;
        assert_eq!(st, StatusCode::OK, "{} {v}", spec.name);
        assert_ne!(result(&v).0["error"], "insufficient_scope");
    }
    assert_eq!(draft_rows(&s), 1, "only the permitted save_draft wrote");
    assert_eq!(outbox_count(&s), 0);
    assert_eq!(audit_count(&s), calls, "one audit row per call");
    assert_eq!(
        count(
            &s,
            "SELECT COUNT(*) FROM agent_audit WHERE result = 'refused'"
        ),
        calls - SPECS.iter().filter(|s| s.scope.is_some()).count() as i64
    );
}

#[tokio::test]
async fn whoami_needs_no_scope() {
    let s = state();
    let a = app(&s, Some(grant(&[])));
    let (st, v) = call(&a, "whoami", json!({})).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(result(&v).0["scopes"], json!([]));
}

#[tokio::test]
async fn a_personal_grant_never_reaches_send_or_organize() {
    let s = state();
    let mut g = grant(&ALL);
    g.personal = true;
    let a = app(&s, Some(g));
    for (tool, args) in [
        (
            "request_send",
            json!({"draft": "agent:1:1", "idem": "idem-0001"}),
        ),
        (
            "move_thread",
            json!({"threads": ["1"], "container": "feed", "idem": "idem-0002"}),
        ),
        ("set_labels", json!({"threads": ["1"], "idem": "idem-0003"})),
        (
            "mark_read",
            json!({"threads": ["1"], "read": true, "idem": "idem-0004"}),
        ),
        (
            "set_todo",
            json!({"threads": ["1"], "todo": true, "idem": "idem-0005"}),
        ),
        (
            "set_project",
            json!({"threads": ["1"], "project": "p", "idem": "idem-0006"}),
        ),
    ] {
        let (st, v) = call(&a, tool, args).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{tool}");
        assert_eq!(result(&v).0["error"], "insufficient_scope");
    }
    let (st, _) = call(&a, "list_drafts", json!({})).await;
    assert_eq!(st, StatusCode::OK);
    let (_, v) = call(&a, "whoami", json!({})).await;
    let sc = result(&v).0["scopes"].to_string();
    assert!(!sc.contains("send.request") && !sc.contains("organize.write"));
}

#[tokio::test]
async fn limits_refuse_with_retry_after_and_strikes_suspend() {
    let s = state();
    let a = app(&s, Some(grant(&ALL)));
    // 60 calls per minute for any tool (a refill can add one when a second ticks over).
    let mut n = 0;
    let (r, err) = loop {
        let (st, v) = call(&a, "whoami", json!({})).await;
        assert_eq!(st, StatusCode::OK, "{v}");
        n += 1;
        assert!(n <= 63, "never limited");
        let (r, err) = result(&v);
        if err {
            break (r.clone(), err);
        }
    };
    assert!(
        n >= 61 && err && r["error"] == "rate_limited" && r["retry_after"].as_u64().unwrap() >= 1
    );
    assert_eq!(
        count(
            &s,
            "SELECT COUNT(*) FROM agent_audit WHERE result = 'refused'"
        ),
        1
    );
    // Another grant does not share the bucket.
    let b = app(&s, Some(grant(&ALL)));
    assert!(!result(&call(&b, "whoami", json!({})).await.1).1);
    // 20 refused calls in 10 minutes suspend the grant: even permitted calls are refused after.
    let c = app(&s, Some(grant(&[])));
    for _ in 0..20 {
        let (st, _) = call(&c, "list_drafts", json!({})).await;
        assert_eq!(st, StatusCode::FORBIDDEN);
    }
    let (_, v) = call(&c, "whoami", json!({})).await;
    assert_eq!(result(&v).0["error"], "grant_suspended");
}

#[tokio::test]
async fn audit_rows_hold_no_body_text() {
    let s = state();
    let a = app(&s, Some(grant(&ALL)));
    let (_, v) = call(
        &a,
        "save_draft",
        json!({"to": ["a@b.co"], "subject": "Hello", "body": "SECRET-BODY-TEXT", "idem": "idem-aaaa"}),
    )
    .await;
    assert!(!result(&v).1, "{v}");
    let args: String =
        s.db.with_conn(|c| Ok(c.query_row("SELECT args FROM agent_audit", [], |r| r.get(0))?))
            .unwrap();
    assert!(!args.contains("SECRET-BODY-TEXT"), "{args}");
    assert!(args.contains("a@b.co") && args.len() <= 200);
}

#[tokio::test]
async fn a_failing_audit_insert_fails_the_call_and_writes_nothing() {
    let s = state();
    let a = app(&s, Some(grant(&ALL)));
    s.db.with_conn(|c| Ok(c.execute_batch("DROP TABLE agent_audit")?))
        .unwrap();
    let (st, v) = call(
        &a,
        "save_draft",
        json!({"to": ["a@b.co"], "subject": "S", "body": "b", "idem": "idem-0001"}),
    )
    .await;
    assert_eq!(st, StatusCode::INTERNAL_SERVER_ERROR, "{v}");
    assert_eq!(draft_rows(&s), 0, "work rolled back");
    assert_eq!(count(&s, "SELECT COUNT(*) FROM agent_idem"), 0);
    // A refusal that cannot be logged fails too.
    let limited = app(&s, Some(grant(&[])));
    let (st, _) = call(&limited, "list_drafts", json!({})).await;
    assert_eq!(st, StatusCode::INTERNAL_SERVER_ERROR);
}
