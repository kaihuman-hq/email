//! Sweep (zero plan F1): batch order, one thread per batch, people never batched, op `sweep`
//! acts on `ids ∩ batch` only, undo, "+ rule", keep, and setup.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, get_thread, upsert_message};
use email_server::db::{Container, Db, now_unix, prefs, smart_rules, thread_state};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::web::api::model::ActionsOut;
use email_server::workflow::{Group, Headers};
use email_server::zero::sweep::{Source, Sweep};
use http_body_util::BodyExt;
use rusqlite::params;
use serde_json::Value;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const DAY: i64 = 86_400;

fn ctx() -> (Router, AppState) {
    let toml = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";
    let cfg = Arc::new(Config::from_toml_str(toml).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, imap_rx) = mpsc::channel(64);
    std::mem::forget(imap_rx);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    (router(state.clone()), state)
}

struct M<'a> {
    id: i64,
    c: Container,
    from: &'a str,
    subject: &'a str,
    ago: i64,
    read: bool,
    list: bool,
    kind: Option<&'a str>,
}

fn put(st: &AppState, m: M<'_>) {
    let now = now_unix();
    st.db
        .with_conn(|c| {
            let mut headers = Headers::new();
            if m.list {
                headers.insert("list-id".into(), format!("<{}>", m.from));
                headers.insert("list-unsubscribe".into(), "<mailto:u@x.example>".into());
            }
            upsert_message(
                c,
                &NewMessage {
                    gm_msgid: m.id * 10,
                    gm_thrid: m.id,
                    imap_uid: m.id as u32,
                    message_id_header: format!("<m{}@x>", m.id),
                    from_addr: m.from.into(),
                    from_name: String::new(),
                    to_addrs: vec!["me@gmail.com".into()],
                    subject: m.subject.into(),
                    body_text: "x".into(),
                    is_read: m.read,
                    received_at: now - m.ago,
                    headers,
                    ..Default::default()
                },
                m.c,
            )?;
            c.execute(
                "UPDATE threads SET notice_kind = ?2 WHERE gm_thrid = ?1",
                params![m.id, m.kind],
            )?;
            Ok(())
        })
        .unwrap();
}

fn notice(st: &AppState, id: i64, from: &str, ago: i64) {
    put(
        st,
        M {
            id,
            c: Container::NeedsAnswer,
            from,
            subject: "Your receipt",
            ago,
            read: false,
            list: false,
            kind: Some("receipt"),
        },
    );
}

const STRIPE: &str = "noreply@stripe.com";
const HUMAN: i64 = 90;

/// The scene of the order test: every source but `proposed`, plus a person.
fn scene(st: &AppState) {
    let na = Container::NeedsAnswer;
    let m = |id, c, from, subject, ago, kind| M {
        id,
        c,
        from,
        subject,
        ago,
        read: false,
        list: false,
        kind,
    };
    // expired: a login code two days old.
    put(
        st,
        m(
            10,
            na,
            "no-reply@accounts.example",
            "Your code is 4821",
            2 * DAY,
            Some("code"),
        ),
    );
    // superseded: CI fail, then ok, of one repo stack.
    let gh = "notifications@github.com";
    put(
        st,
        m(
            20,
            na,
            gh,
            "[acme/app] Run failed: CI",
            5 * 3600,
            Some("ci"),
        ),
    );
    put(
        st,
        m(21, na, gh, "[acme/app] Run succeeded: CI", 3600, Some("ci")),
    );
    st.db
        .with_conn(|c| {
            let g = Group {
                kind: "github".into(),
                key: "github:acme/app".into(),
                title: "acme/app".into(),
            };
            for id in [20, 21] {
                email_server::db::workflow::set_group(c, id, Some(&g))?;
            }
            Ok(())
        })
        .unwrap();
    // notice: three Stripe receipts.
    for (id, ago) in [(30, 3600), (31, 2 * 3600), (32, 3 * 3600)] {
        notice(st, id, STRIPE, ago);
    }
    // feed: two unread digests with List-Unsubscribe.
    for (id, ago) in [(40, 3600), (41, 2 * DAY)] {
        put(
            st,
            M {
                list: true,
                ..m(
                    id,
                    Container::Feed,
                    "digest@dev.example",
                    "Top posts",
                    ago,
                    None,
                )
            },
        );
    }
    // todo:stale: a person's to-do from 20 days ago.
    put(
        st,
        m(
            50,
            Container::Done,
            "mia@friends.example",
            "Photos",
            20 * DAY,
            None,
        ),
    );
    st.db
        .with_conn(|c| {
            thread_state::set_todo(c, 50, true, Some("needs-answer"))?;
            Ok(())
        })
        .unwrap();
    // rest: one old unread Feed single.
    put(
        st,
        M {
            list: true,
            ..m(
                60,
                Container::Feed,
                "news@library.example",
                "December events",
                5 * DAY,
                None,
            )
        },
    );
    // A person in Needs answer: never batched.
    put(
        st,
        m(HUMAN, na, "jonas@friends.example", "Dinner?", 3600, None),
    );
}

fn sweep(st: &AppState) -> Sweep {
    st.db
        .with_conn(|c| email_server::zero::sweep::batches(c, now_unix(), &["me@gmail.com".into()]))
        .unwrap()
}

async fn call(app: &Router, method: &str, uri: &str, body: &str) -> (StatusCode, String) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, common::bearer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

async fn ops(app: &Router, ops: Value) -> ActionsOut {
    let (st, b) = call(
        app,
        "POST",
        "/api/v1/actions",
        &serde_json::json!({ "ops": ops }).to_string(),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    serde_json::from_str(&b).unwrap()
}

fn container(st: &AppState, id: i64) -> String {
    st.db
        .with_conn(|c| Ok(get_thread(c, id)?.unwrap().container))
        .unwrap()
}

fn trashed(st: &AppState, id: i64) -> bool {
    st.db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT trashed_at IS NOT NULL FROM threads WHERE gm_thrid = ?1",
                [id],
                |r| r.get(0),
            )?)
        })
        .unwrap()
}

#[tokio::test]
async fn batches_come_in_source_order_one_thread_once_people_never() {
    let (app, st) = ctx();
    scene(&st);
    let sw = sweep(&st);
    let got: Vec<(&str, Source)> = sw
        .batches
        .iter()
        .map(|b| (b.id.as_str(), b.source))
        .collect();
    assert_eq!(
        got,
        vec![
            ("expired:code", Source::Expired),
            ("superseded:github:acme/app", Source::Superseded),
            ("notice:from:noreply@stripe.com", Source::Notice),
            ("notice:stack:github:acme/app", Source::Notice),
            ("feed:from:digest@dev.example", Source::Feed),
            ("todo:stale", Source::Todo),
            ("rest", Source::Rest),
        ],
        "{sw:#?}"
    );
    let mut all: Vec<&String> = sw.batches.iter().flat_map(|b| &b.ids).collect();
    let n = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), n, "a thread in two batches");
    assert!(!all.contains(&&HUMAN.to_string()), "a person was batched");
    assert_eq!(sw.total, n as i64);
    assert_eq!(
        sw.est_seconds,
        7 * email_server::zero::sweep::SECONDS_PER_BATCH
    );

    let b = |id: &str| sw.batches.iter().find(|b| b.id == id).unwrap();
    let stripe = b("notice:from:noreply@stripe.com");
    assert_eq!(stripe.ids, vec!["30", "31", "32"]);
    assert_eq!(stripe.count, 3);
    assert_eq!(stripe.unread, 3);
    assert_eq!(stripe.sample.len(), 3);
    assert_eq!(stripe.suggest.to.as_deref(), Some("feed"));
    assert_eq!(stripe.avatar.as_ref().unwrap().addr, STRIPE);
    let rule = stripe.rule.as_ref().expect("plain rule hint");
    assert_eq!(rule.key, "from:noreply@stripe.com");
    assert_eq!(b("superseded:github:acme/app").ids, vec!["20"]);
    assert_eq!(b("notice:stack:github:acme/app").ids, vec!["21"]);
    let feed = b("feed:from:digest@dev.example");
    assert_eq!(
        feed.suggest.action,
        email_server::zero::sweep::Action::UnsubDelete
    );
    let todo = b("todo:stale");
    assert_eq!(todo.suggest.action, email_server::zero::sweep::Action::Keep);
    assert_eq!(
        b("expired:code").suggest.action,
        email_server::zero::sweep::Action::Delete
    );
    assert!(sw.setup.notice_rules && sw.setup.feed_expire);

    // The same through the API (ids are strings).
    let (code, body) = call(&app, "GET", "/api/v1/sweep?tzo=-60", "").await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["batches"][2]["id"], "notice:from:noreply@stripe.com");
    assert_eq!(v["batches"][2]["ids"][0], "30");
    assert_eq!(v["batches"][2]["suggest"]["action"], "move");
}

#[tokio::test]
async fn op_acts_on_the_batch_intersection_and_undo_restores() {
    let (app, st) = ctx();
    scene(&st);
    // 31 is in the batch, 90 (a person) and 40 (another batch) are not.
    let out = ops(
        &app,
        serde_json::json!([{"op":"sweep","batch":"notice:from:noreply@stripe.com",
            "ids":["30","31","90","40"],"action":"delete","rule":false}]),
    )
    .await;
    let r = &out.results[0];
    assert!(r.ok, "{r:?}");
    assert_eq!(
        r.done.as_deref(),
        Some(&["30".to_string(), "31".to_string()][..])
    );
    assert!(r.rule_id.is_none());
    assert!(trashed(&st, 30) && trashed(&st, 31));
    assert!(!trashed(&st, 32) && !trashed(&st, HUMAN) && !trashed(&st, 40));
    let undo = r.undo.clone().expect("undo");
    let back = ops(&app, serde_json::to_value(&undo).unwrap()).await;
    assert!(back.results.iter().all(|r| r.ok), "{back:?}");
    assert!(!trashed(&st, 30) && !trashed(&st, 31));
    assert_eq!(container(&st, 30), "needs-answer");

    // Done of the Feed batch; undo puts it back.
    let out = ops(
        &app,
        serde_json::json!([{"op":"sweep","batch":"feed:from:digest@dev.example",
            "ids":["40","41"],"action":"done"}]),
    )
    .await;
    assert!(out.results[0].ok);
    assert_eq!(container(&st, 40), "done");
    let undo = out.results[0].undo.clone().unwrap();
    ops(&app, serde_json::to_value(&undo).unwrap()).await;
    assert_eq!(container(&st, 40), "feed");
    assert_eq!(container(&st, 41), "feed");
}

#[tokio::test]
async fn rule_is_saved_with_the_act_and_undo_removes_it() {
    let (app, st) = ctx();
    scene(&st);
    let out = ops(
        &app,
        serde_json::json!([{"op":"sweep","batch":"notice:from:noreply@stripe.com",
            "ids":["30","31","32"],"action":"move","to":"feed","rule":true}]),
    )
    .await;
    let r = &out.results[0];
    assert!(r.ok, "{r:?}");
    let id = r.rule_id.expect("rule saved");
    let rules = st.db.with_conn(|c| smart_rules::list(c)).unwrap();
    assert!(rules.iter().any(|x| x.id == id));
    assert_eq!(container(&st, 32), "feed");
    // Sweep logs the decision with via = sweep.
    let via: String = st
        .db
        .with_conn(|c| {
            Ok(
                c.query_row("SELECT via FROM triage_log WHERE gm_thrid = 30", [], |r| {
                    r.get(0)
                })?,
            )
        })
        .unwrap();
    assert_eq!(via, "sweep");
    let undo = r.undo.clone().unwrap();
    ops(&app, serde_json::to_value(&undo).unwrap()).await;
    let rules = st.db.with_conn(|c| smart_rules::list(c)).unwrap();
    assert!(!rules.iter().any(|x| x.id == id));
    assert_eq!(container(&st, 32), "needs-answer");
}

#[tokio::test]
async fn keep_hides_the_batch_until_a_new_thread_joins() {
    let (app, st) = ctx();
    scene(&st);
    let out = ops(
        &app,
        serde_json::json!([{"op":"sweep","batch":"notice:from:noreply@stripe.com",
            "ids":["30","31","32"],"action":"keep"}]),
    )
    .await;
    assert!(out.results[0].ok);
    let has = |sw: &Sweep| {
        sw.batches
            .iter()
            .any(|b| b.id == "notice:from:noreply@stripe.com")
    };
    assert!(!has(&sweep(&st)));
    assert_eq!(container(&st, 30), "needs-answer");
    notice(&st, 33, STRIPE, 60);
    let sw = sweep(&st);
    assert!(has(&sw));
    // Undo of a keep shows the batch again (without the new thread too).
    let undo = out.results[0].undo.clone().unwrap();
    ops(&app, serde_json::to_value(&undo).unwrap()).await;
    assert!(has(&sweep(&st)));
}

#[tokio::test]
async fn setup_writes_notice_rules_and_expiry_prefs() {
    let (app, st) = ctx();
    scene(&st);
    let (code, body) = call(
        &app,
        "POST",
        "/api/v1/sweep/setup",
        r#"{"notice_rules":["code","shipping","ci"],"feed_expire_days":7,"records_expire_days":30}"#,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    let ids = v["rules"].as_array().unwrap();
    assert_eq!(ids.len(), 3);
    let rules = st.db.with_conn(|c| smart_rules::list(c)).unwrap();
    assert_eq!(rules.len(), 3);
    let p = st.db.with_conn(|c| prefs::load(c)).unwrap();
    assert_eq!(
        (p.feed_expire_days.as_str(), p.records_expire_days.as_str()),
        ("7", "30")
    );
    let sw = sweep(&st);
    assert!(!sw.setup.notice_rules && !sw.setup.feed_expire);
    // An unknown kind is refused.
    let (code, _) = call(
        &app,
        "POST",
        "/api/v1/sweep/setup",
        r#"{"notice_rules":["bogus"]}"#,
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn moved_threads_do_not_come_back_as_a_feed_batch() {
    let (app, st) = ctx();
    scene(&st);
    let out = ops(
        &app,
        serde_json::json!([{"op":"sweep","batch":"notice:from:noreply@stripe.com",
            "ids":["30","31","32"],"action":"move","to":"feed"}]),
    )
    .await;
    assert!(out.results[0].ok, "{:?}", out.results[0]);
    assert_eq!(container(&st, 30), "feed");
    let via: Vec<String> = st
        .db
        .with_conn(|c| {
            let mut s = c.prepare("SELECT via FROM triage_log WHERE action = 'move:feed'")?;
            let v = s
                .query_map([], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(v)
        })
        .unwrap();
    assert_eq!(via, vec!["sweep", "sweep", "sweep"]);
    let sw = sweep(&st);
    for b in &sw.batches {
        for id in ["30", "31", "32"] {
            assert!(!b.ids.iter().any(|i| i == id), "{id} back in {}", b.id);
        }
    }
    // Undo moves them back and they are a notice batch again.
    let undo = out.results[0].undo.clone().unwrap();
    ops(&app, serde_json::to_value(&undo).unwrap()).await;
    let sw = sweep(&st);
    assert!(
        sw.batches
            .iter()
            .any(|b| b.id == "notice:from:noreply@stripe.com"),
        "{sw:#?}"
    );
}

#[tokio::test]
async fn failed_unsubscribe_deletes_nothing() {
    let (app, st) = ctx();
    let from = "promo@shop.example";
    for (id, ago) in [(70, 3600), (71, 2 * DAY)] {
        put(
            &st,
            M {
                id,
                c: Container::Feed,
                from,
                subject: "Sale",
                ago,
                read: false,
                list: true,
                kind: None,
            },
        );
    }
    // One-click to a host the unsubscribe refuses (`.localhost`): it fails without a request.
    st.db
        .with_conn(|c| {
            c.execute(
                "UPDATE messages SET headers_json = ?1 WHERE gm_thrid IN (70, 71)",
                [serde_json::json!({
                    "list-id": "<promo.shop.example>",
                    "list-unsubscribe": "<https://u.localhost/x>",
                    "list-unsubscribe-post": "List-Unsubscribe=One-Click",
                })
                .to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    let batch = format!("feed:from:{from}");
    assert!(sweep(&st).batches.iter().any(|b| b.id == batch));
    let (code, body) = call(
        &app,
        "POST",
        "/api/v1/actions",
        &serde_json::json!({ "ops": [{"op":"sweep","batch":batch,
            "ids":["70","71"],"action":"unsub_delete"}] })
        .to_string(),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    let r = &v["results"][0];
    assert_eq!(r["unsub_failed"], true, "{body}");
    assert_eq!(r["done"], serde_json::json!([]), "{body}");
    assert!(!trashed(&st, 70) && !trashed(&st, 71));
    // The batch stays.
    assert!(sweep(&st).batches.iter().any(|b| b.id == batch));
}
