//! Agent API, drafts (plan WP-C security tests 2, 3, 4, 6, 8): isolation, adoption, no send path,
//! hostile arguments, idempotency, and the import rule of the agent module.

mod agent_support;
use agent_support::*;

use axum::http::StatusCode;
use email_server::agent::contract::Scope;
use email_server::db::drafts::{self, Draft, Put};
use email_server::db::{agent_data, gmail_drafts};
use serde_json::{Value, json};

/// Every write test calls this around its tool calls: the outbox never changes.
async fn assert_outbox_unchanged<F, Fut>(s: &email_server::web::AppState, f: F)
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let before = outbox_count(s);
    f().await;
    assert_eq!(outbox_count(s), before, "a tool call touched the outbox");
}

fn owner_put(s: &email_server::web::AppState, key: &str, body: &str) {
    s.db.with_conn(|c| {
        let d = Draft {
            key: key.into(),
            body: body.into(),
            fields: json!({"to": "o@x.example", "subject": "mine"}).to_string(),
            updated_at: 4_000_000_000_000,
            rev: 0,
        };
        assert!(matches!(drafts::put(c, &d, None, &[], 10)?, Put::Saved(_)));
        Ok(())
    })
    .unwrap();
}

#[tokio::test]
async fn round_trip_and_owner_shape() {
    let s = state();
    let a = app(&s, Some(grant(&ALL)));
    assert_outbox_unchanged(&s, || async {
        let key = save(&a, "idem-0001", "x@y.zz", "Hello\nworld").await;
        assert!(key.starts_with("agent:"));
        let (_, v) = call(&a, "get_draft", json!({"draft": key})).await;
        let (r, err) = result(&v);
        assert!(!err, "{v}");
        assert_eq!((r["body"].as_str(), r["to"].as_str(), r["from"].as_str()), (Some("Hello\nworld"), Some("x@y.zz"), Some("me@a.com")));
        assert_eq!(r["send_requested"], false);
        // Same JSON shape as a composer draft: the owner can open it.
        let row = s.db.with_conn(|c| drafts::get(c, &key)).unwrap().unwrap();
        let f: Value = serde_json::from_str(&row.fields).unwrap();
        for k in ["to", "cc", "bcc", "subject", "mode", "from"] {
            assert!(f[k].is_string(), "{k}");
        }
        assert_eq!(f["bcc"], "");
        // list, update in place, delete
        let (_, v) = call(&a, "list_drafts", json!({})).await;
        assert_eq!(result(&v).0["drafts"].as_array().unwrap().len(), 1);
        let (_, v) = call(
            &a,
            "save_draft",
            json!({"draft": key, "to": ["x@y.zz", "z@y.zz"], "cc": ["c@y.zz"], "subject": "S2", "body": "B2", "idem": "idem-0002"}),
        )
        .await;
        assert!(!result(&v).1, "{v}");
        assert_eq!(draft_rows(&s), 1);
        let (_, v) = call(&a, "get_draft", json!({"draft": key})).await;
        assert_eq!(result(&v).0["to"], "x@y.zz, z@y.zz");
        assert_eq!(result(&v).0["cc"], "c@y.zz");
        let (_, v) = call(&a, "delete_draft", json!({"draft": key, "idem": "idem-0003"})).await;
        assert!(!result(&v).1, "{v}");
        assert_eq!(draft_rows(&s), 0);
    })
    .await;
}

#[tokio::test]
async fn from_is_the_identity_the_thread_was_addressed_to() {
    let s = state();
    thread(&s, 11, &["Other <other@b.com>"]);
    thread(&s, 12, &["nobody@z.example"]);
    let a = app(&s, Some(grant(&ALL)));
    for (thr, from) in [(11, "other@b.com"), (12, "me@a.com")] {
        let (_, v) = call(
            &a,
            "save_draft",
            json!({"to": ["x@y.zz"], "subject": "Re", "body": "b", "thread": thr.to_string(), "idem": format!("idem-t{thr}00")}),
        )
        .await;
        assert_eq!(result(&v).0["from"], from, "{v}");
    }
    // The agent cannot choose.
    let (_, v) = call(
        &a,
        "save_draft",
        json!({"to": ["x@y.zz"], "subject": "s", "body": "b", "from": "other@b.com", "idem": "idem-from1"}),
    )
    .await;
    assert_eq!(result(&v).0["error"], "invalid_arguments");
    let (_, v) = call(
        &a,
        "save_draft",
        json!({"to": ["x@y.zz"], "subject": "s", "body": "b", "thread": "999", "idem": "idem-from2"}),
    )
    .await;
    assert_eq!(result(&v).0["error"], "not_found");
}

#[tokio::test]
async fn grants_and_the_owner_are_isolated() {
    let s = state();
    let (ga, gb) = (grant(&ALL), grant(&ALL));
    let (x, y) = (app(&s, Some(ga.clone())), app(&s, Some(gb.clone())));
    let kx = save(&x, "idem-0001", "a@b.co", "X body").await;
    let ky = save(&y, "idem-0001", "a@b.co", "Y body").await;
    for k in ["new", "1700", "resend:5", "new:7"] {
        owner_put(&s, k, "owner");
    }
    let rows = draft_rows(&s);
    assert_outbox_unchanged(&s, || async {
        let mut n = 0;
        // Y's key, owner keys and malformed keys, through every tool that takes a draft.
        let bad = [
            ky.clone(),
            "new".into(),
            "1700".into(),
            "resend:5".into(),
            "new:7".into(),
            format!("{kx}:"),
            format!("agent:{}:%31", ga.id),
            format!("agent:{}:..", ga.id),
            format!("agent:{}:1%00", ga.id),
            format!("agent:..:{}", 1),
            format!("agent:{}:{}", ga.id, "9".repeat(81)),
            "agent:".into(),
            String::new(),
        ];
        for (idx, key) in bad.iter().enumerate() {
            for (tool, extra) in [
                ("get_draft", json!({})),
                ("delete_draft", json!({})),
                ("request_send", json!({})),
            ] {
                // The send-request bucket holds 10 per hour.
                if tool == "request_send" && idx >= 9 {
                    continue;
                }
                n += 1;
                let mut args = json!({"draft": key});
                if tool != "get_draft" {
                    args["idem"] = json!(format!("idem-b{n:04}"));
                }
                args.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
                let (st, v) = call(&x, tool, args).await;
                assert_eq!(st, StatusCode::OK);
                let (r, err) = result(&v);
                assert!(err, "{tool} {key:?}: {v}");
                assert!(["not_found", "invalid_draft"].contains(&r["error"].as_str().unwrap()), "{tool} {key:?}");
            }
            n += 1;
            let (_, v) = call(
                &x,
                "save_draft",
                json!({"draft": key, "to": ["a@b.co"], "subject": "hijack", "body": "HIJACK", "idem": format!("idem-b{n:04}")}),
            )
            .await;
            assert!(result(&v).1, "save over {key:?}: {v}");
        }
    })
    .await;
    assert_eq!(draft_rows(&s), rows, "no row appeared or vanished");
    let body = |k: &str| {
        s.db.with_conn(|c| Ok(drafts::get(c, k)?.map(|d| d.body)))
            .unwrap()
    };
    assert_eq!(body(&ky).as_deref(), Some("Y body"));
    assert_eq!(body("new").as_deref(), Some("owner"));
    assert_eq!(body("resend:5").as_deref(), Some("owner"));
    // Lists show only the grant's own.
    let (_, v) = call(&x, "list_drafts", json!({})).await;
    let ids: Vec<&str> = result(&v).0["drafts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["draft"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [kx.as_str()]);
    // The SQL itself refuses a foreign grant.
    s.db.with_conn(|c| {
        assert!(agent_data::get(c, &gb.id, &kx)?.is_none());
        assert!(!agent_data::delete(c, &gb.id, &kx)?);
        assert!(!agent_data::update(c, &gb.id, &kx, "b", "{}", 1)?);
        assert!(!agent_data::flag_send(c, &gb.id, &kx, 1)?);
        assert!(agent_data::get(c, &ga.id, "new")?.is_none());
        Ok(())
    })
    .unwrap();
}

#[tokio::test]
async fn adoption_by_the_owner_and_the_gmail_mirror() {
    let s = state();
    let a = app(&s, Some(grant(&ALL)));
    let key = save(&a, "idem-0001", "a@b.co", "text").await;
    let (_, v) = call(
        &a,
        "request_send",
        json!({"draft": key, "idem": "idem-0002"}),
    )
    .await;
    assert_eq!(result(&v).0["status"], "held");
    let due = |s: &email_server::web::AppState| {
        s.db.with_conn(|c| Ok(gmail_drafts::due(c, 10_000_000_000, 0)?.len()))
            .unwrap()
    };
    assert_eq!(due(&s), 0, "an agent draft is never mirrored");
    assert_eq!(
        s.db.with_conn(|c| gmail_drafts::next_due_at(c, 0)).unwrap(),
        None
    );
    assert_eq!(
        s.db.with_conn(|c| gmail_drafts::retire_emptied(c, 10_000_000_000, 0))
            .unwrap(),
        0
    );
    // The owner sees it in the draft list.
    let listed = s.db.with_conn(|c| drafts::list_new(c)).unwrap();
    assert!(listed.iter().any(|l| l.key == key && l.origin == "agent"));
    // The owner saves it in the web app: adopted.
    owner_put(&s, &key, "edited by the owner");
    assert_eq!(due(&s), 1, "after adoption the mirror may take it");
    let (_, v) = call(&a, "get_draft", json!({"draft": key})).await;
    assert_eq!(result(&v).0["error"], "not_found");
    let (_, v) = call(
        &a,
        "request_send",
        json!({"draft": key, "idem": "idem-0003"}),
    )
    .await;
    assert_eq!(result(&v).0["error"], "not_found");
    let (_, v) = call(
        &a,
        "delete_draft",
        json!({"draft": key, "idem": "idem-0004"}),
    )
    .await;
    assert_eq!(result(&v).0["error"], "not_found");
    let (_, v) = call(&a, "save_draft", json!({"draft": key, "to": ["a@b.co"], "subject": "s", "body": "AGENT", "idem": "idem-0005"})).await;
    assert_eq!(result(&v).0["error"], "not_found");
    let row = s.db.with_conn(|c| drafts::get(c, &key)).unwrap().unwrap();
    assert_eq!(row.body, "edited by the owner");
    let flag: Option<i64> =
        s.db.with_conn(|c| {
            Ok(c.query_row(
                "SELECT send_requested_at FROM drafts WHERE key = ?1",
                [&key],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(flag, None, "adoption clears the request");
}

#[tokio::test]
async fn request_send_only_flags_and_has_limits() {
    let s = state();
    let a = app(&s, Some(grant(&ALL)));
    assert_outbox_unchanged(&s, || async {
        let key = save(&a, "idem-0001", "a@b.co", "t").await;
        let (_, v) = call(&a, "request_send", json!({"draft": key, "idem": "idem-0002"})).await;
        let (r, err) = result(&v);
        assert!(!err);
        assert_eq!((r["status"].as_str(), r["note"].as_str()), (Some("held"), Some("waits for the owner")));
        let (_, v) = call(&a, "get_draft", json!({"draft": key})).await;
        assert_eq!(result(&v).0["send_requested"], true);
        // Editing it withdraws the request.
        let (_, v) = call(&a, "save_draft", json!({"draft": key, "to": ["a@b.co"], "subject": "S", "body": "t2", "idem": "idem-0003"})).await;
        assert!(!result(&v).1);
        let (_, v) = call(&a, "get_draft", json!({"draft": key})).await;
        assert_eq!(result(&v).0["send_requested"], false);
        // A send-request grant that is not drafts.write still cannot write drafts.
        let only = app(&s, Some(grant(&[Scope::SendRequest])));
        let (st, _) = call(&only, "save_draft", json!({"to": ["a@b.co"], "subject": "S", "body": "x", "idem": "idem-0004"})).await;
        assert_eq!(st, StatusCode::FORBIDDEN);
    })
    .await;
    // 10 pending at most; day cap 30 from the database.
    let g = grant(&ALL);
    let b = app(&s, Some(g.clone()));
    s.db.with_conn(|c| {
        for i in 0..11 {
            let k = agent_data::insert(c, &g.id, "b", "{}", 1)?;
            if i < 10 {
                assert!(agent_data::flag_send(c, &g.id, &k, 1)?);
            }
        }
        Ok(())
    })
    .unwrap();
    let last = format!("agent:{}:{}", g.id, 11);
    let (_, v) = call(
        &b,
        "request_send",
        json!({"draft": last, "idem": "idem-0010"}),
    )
    .await;
    assert_eq!(result(&v).0["error"], "too_many_pending");
    let g2 = grant(&ALL);
    let c = app(&s, Some(g2.clone()));
    let k = save(&c, "idem-0001", "a@b.co", "t").await;
    s.db.with_conn(|conn| {
        for _ in 0..30 {
            agent_data::bump_today(conn, &g2.id, "send", email_server::db::now_unix())?;
        }
        Ok(())
    })
    .unwrap();
    let (_, v) = call(&c, "request_send", json!({"draft": k, "idem": "idem-0011"})).await;
    assert_eq!(result(&v).0["error"], "daily_limit");
    assert_eq!(outbox_count(&s), 0);
}

#[tokio::test]
async fn hostile_arguments_never_make_a_draft() {
    let s = state();
    let a = app(&s, Some(grant(&ALL)));
    let ok = |extra: Value| {
        let mut v = json!({"to": ["a@b.co"], "subject": "S", "body": "B"});
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        v
    };
    let long_body = "x".repeat(64 * 1024 + 1);
    let mut cases = vec![
        ok(json!({"to": ["a@b.co\r\nBcc: evil@x.zz"]})),
        ok(json!({"to": ["a@b.co\nBcc: evil@x.zz"]})),
        ok(json!({"to": ["a@b.co, d@e.fg"]})),
        ok(json!({"to": ["a@b.co;d@e.fg"]})),
        ok(json!({"to": ["<x@y.zz>"]})),
        ok(json!({"to": ["<x@y.zz><z@y.zz>"]})),
        ok(json!({"to": ["Name <x@y.zz>"]})),
        ok(json!({"to": ["x@y.zz (comment)"]})),
        ok(json!({"to": ["\"a b\"@y.zz"]})),
        ok(json!({"to": ["x\u{0}@y.zz"]})),
        ok(json!({"to": []})),
        ok(json!({"to": ["a@b.co"], "cc": ["x@y.zz\r\nBcc: e@x.zz"]})),
        ok(json!({"cc": ["a@b.co,d@e.fg"]})),
        ok(json!({"subject": "Hi\r\nBcc: evil@x.zz"})),
        ok(json!({"subject": "Hi\nX: y"})),
        ok(json!({"subject": "Hi\u{0}"})),
        ok(json!({"subject": "x".repeat(201)})),
        ok(json!({"body": long_body})),
        ok(json!({"body": "a\u{0}b"})),
        ok(json!({"bcc": ["x@y.zz"]})),
        ok(json!({"to": (0..11).map(|i| format!("a{i}@b.co")).collect::<Vec<_>>()})),
        ok(json!({"thread": "1; DROP TABLE drafts"})),
        ok(json!({"thread": "-1"})),
        ok(json!({"thread": "1e3"})),
    ];
    // SQL / FTS metacharacters are plain text, not refused, and do no harm.
    let text = "' OR 1=1; -- \" * NEAR ( ) : x";
    assert_outbox_unchanged(&s, || async {
        for (i, c) in cases.drain(..).enumerate() {
            let mut c = c;
            c["idem"] = json!(format!("idem-h{i:04}"));
            // A fresh grant each (the draft bucket allows 20 saves per hour).
            let one = app(&s, Some(grant(&ALL)));
            let (st, v) = call(&one, "save_draft", c.clone()).await;
            assert_eq!(st, StatusCode::OK);
            let (r, err) = result(&v);
            assert!(err, "accepted {c}: {v}");
            assert!(r["error"].as_str().is_some());
        }
        assert_eq!(draft_rows(&s), 0);
        let (_, v) = call(&a, "save_draft", json!({"to": ["a@b.co"], "subject": text, "body": text, "idem": "idem-sql01"})).await;
        assert!(!result(&v).1, "{v}");
        // exactly 64 KB is fine
        let (_, v) = call(&a, "save_draft", json!({"to": ["a@b.co"], "subject": "S", "body": "y".repeat(64 * 1024), "idem": "idem-sql02"})).await;
        assert!(!result(&v).1, "{v}");
    })
    .await;
    assert_eq!(draft_rows(&s), 2);
    let tables: i64 = count(
        &s,
        "SELECT COUNT(*) FROM sqlite_master WHERE name = 'drafts'",
    );
    assert_eq!(tables, 1);
    let subj: String =
        s.db.with_conn(|c| {
            Ok(c.query_row(
                "SELECT fields FROM drafts ORDER BY rowid LIMIT 1",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert!(subj.contains("OR 1=1"));
}

#[tokio::test]
async fn fifty_drafts_per_grant() {
    let s = state();
    let g = grant(&ALL);
    let a = app(&s, Some(g.clone()));
    s.db.with_conn(|c| {
        for _ in 0..50 {
            agent_data::insert(c, &g.id, "b", "{}", 1)?;
        }
        Ok(())
    })
    .unwrap();
    let (_, v) = call(
        &a,
        "save_draft",
        json!({"to": ["a@b.co"], "subject": "S", "body": "x", "idem": "idem-0001"}),
    )
    .await;
    assert_eq!(result(&v).0["error"], "draft_limit");
    // Another grant is not affected.
    let b = app(&s, Some(grant(&ALL)));
    save(&b, "idem-0001", "a@b.co", "x").await;
}

#[tokio::test]
async fn idempotency() {
    let s = state();
    let a = app(&s, Some(grant(&ALL)));
    let args = json!({"to": ["a@b.co"], "subject": "S", "body": "b", "idem": "idem-0001"});
    let (_, first) = call(&a, "save_draft", args.clone()).await;
    // Same key order or not: same arguments.
    let reordered = json!({"idem": "idem-0001", "body": "b", "subject": "S", "to": ["a@b.co"]});
    let (_, second) = call(&a, "save_draft", reordered).await;
    assert_eq!(result(&first).0, result(&second).0);
    assert_eq!(draft_rows(&s), 1, "one write");
    // Other arguments with the same key.
    let (_, v) = call(
        &a,
        "save_draft",
        json!({"to": ["a@b.co"], "subject": "S", "body": "OTHER", "idem": "idem-0001"}),
    )
    .await;
    assert_eq!(result(&v).0["error"], "idem_conflict");
    // Another tool with the same key.
    let (_, v) = call(
        &a,
        "delete_draft",
        json!({"draft": result(&first).0["draft"], "idem": "idem-0001"}),
    )
    .await;
    assert_eq!(result(&v).0["error"], "idem_conflict");
    assert_eq!(draft_rows(&s), 1);
    // Missing or malformed key.
    for args in [
        json!({"to": ["a@b.co"], "subject": "S", "body": "b"}),
        json!({"to": ["a@b.co"], "subject": "S", "body": "b", "idem": ""}),
        json!({"to": ["a@b.co"], "subject": "S", "body": "b", "idem": 7}),
        json!({"to": ["a@b.co"], "subject": "S", "body": "b", "idem": "has space!"}),
    ] {
        let (_, v) = call(&a, "save_draft", args.clone()).await;
        assert!(
            ["idem_required", "invalid_idem"].contains(&result(&v).0["error"].as_str().unwrap()),
            "{args}"
        );
    }
    assert_eq!(draft_rows(&s), 1);
    // The same key of another grant is its own.
    let b = app(&s, Some(grant(&ALL)));
    save(&b, "idem-0001", "a@b.co", "b").await;
    assert_eq!(draft_rows(&s), 2);
    // Keys expire after 24 h.
    s.db.with_conn(|c| Ok(c.execute("UPDATE agent_idem SET at = at - 90000", [])?))
        .unwrap();
    let (_, v) = call(
        &a,
        "save_draft",
        json!({"to": ["a@b.co"], "subject": "S", "body": "OTHER", "idem": "idem-0001"}),
    )
    .await;
    assert!(!result(&v).1, "{v}");
}

#[test]
fn agent_files_import_no_send_path() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/agent");
    for f in ["ops.rs", "mcp.rs", "drafts.rs", "idem.rs"] {
        let text = std::fs::read_to_string(dir.join(f)).unwrap();
        for bad in ["outbox::", "web::", "sender::", "reqwest"] {
            assert!(!text.contains(bad), "{f} mentions {bad}");
        }
    }
    let data = std::fs::read_to_string(dir.join("../db/agent_data.rs")).unwrap();
    assert!(
        !data.contains("outbox"),
        "agent_data must not touch the outbox"
    );
}

#[tokio::test]
async fn agent_drafts_do_not_count_against_or_evict_owner_drafts() {
    let s = state();
    for i in 0..150 {
        owner_put(&s, &format!("{}", 1000 + i), "owner");
    }
    s.db.with_conn(|c| {
        for g in 0..4 {
            let gid = format!("{:016x}", 0x9000 + g);
            for n in 0..agent_data::MAX_DRAFTS {
                agent_data::insert(c, &gid, "agent body", "{}", 5 + n)?;
            }
        }
        Ok(())
    })
    .unwrap();
    owner_put(&s, "new", "one more");
    let owner = count(&s, "SELECT COUNT(*) FROM drafts WHERE origin <> 'agent'");
    let agent = count(&s, "SELECT COUNT(*) FROM drafts WHERE origin = 'agent'");
    assert_eq!((owner, agent), (151, 200));
    assert_eq!(count(&s, "SELECT COUNT(*) FROM gmail_drafts_trash"), 0);
}

#[tokio::test]
async fn save_draft_reply_to_a_trashed_thread_is_not_found() {
    let s = state();
    thread(&s, 77, &["me@a.com"]);
    s.db.with_conn(|c| Ok(c.execute("UPDATE threads SET trashed_at = 5 WHERE gm_thrid = 77", [])?))
        .unwrap();
    let a = app(&s, Some(grant(&ALL)));
    let (_, v) = call(
        &a,
        "save_draft",
        json!({"to": ["x@y.zz"], "subject": "s", "body": "b", "thread": "77", "idem": "idem-trash1"}),
    )
    .await;
    let (r, err) = result(&v);
    assert!(err && r["error"] == "not_found", "{v}");
    assert_eq!(draft_rows(&s), 0);
}

/// A reply draft must not target mail the agent may not see: the owner's send would quote it.
#[tokio::test]
async fn save_draft_refuses_withheld_and_screener_threads() {
    let s = state();
    thread(&s, 78, &["me@a.com"]);
    thread(&s, 79, &["me@a.com"]);
    s.db.with_conn(|c| {
        c.execute(
            "UPDATE messages SET subject = 'Your sign-in code', body_text = 'code 482913', \
             from_addr = 'noreply@accounts.example' WHERE gm_thrid = 78",
            [],
        )?;
        c.execute(
            "UPDATE threads SET subject = 'Your sign-in code' WHERE gm_thrid = 78",
            [],
        )?;
        Ok(c.execute(
            "UPDATE threads SET container = 'screener' WHERE gm_thrid = 79",
            [],
        )?)
    })
    .unwrap();
    let a = app(&s, Some(grant(&ALL)));
    for (t, want) in [("78", "withheld_thread"), ("79", "screener_thread")] {
        let (_, v) = call(
            &a,
            "save_draft",
            json!({"to": ["x@y.zz"], "subject": "s", "body": "b", "thread": t, "idem": format!("idem-wh{t}0")}),
        )
        .await;
        let (r, err) = result(&v);
        assert!(err && r["error"] == want, "{t}: {v}");
    }
    assert_eq!(draft_rows(&s), 0);
}
