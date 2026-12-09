//! fix2 search: result pages come from a ranked snapshot taken with page 1 (`?snap=&n=`), so own
//! removals and new mail never repeat or skip a row.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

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

fn add(state: &AppState, id: i64, body: &str, at: i64) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: format!("s{id}@x.com"),
                subject: format!("subject {id}"),
                body_text: body.into(),
                received_at: at,
                ..Default::default()
            };
            upsert_message(conn, &m, Container::Done)?;
            Ok(())
        })
        .unwrap();
}

async fn get(app: &Router, uri: &str) -> (StatusCode, String) {
    let req = Request::get(uri)
        .header(header::COOKIE, common::cookie())
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned())
}

fn thrids(h: &str) -> Vec<i64> {
    h.split("data-thrid=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next()?.parse().ok())
        .collect()
}

/// The next tail's URL (`&amp;` decoded).
fn tail(h: &str) -> Option<String> {
    let i = h.find("li class=\"more\"")?;
    let s = &h[i..];
    let u = s.split("hx-get=\"").nth(1)?.split('"').next()?;
    Some(u.replace("&amp;", "&"))
}

/// 250 matching threads; relevance differs (word repeated), so `best` is not date order.
fn fill(state: &AppState) {
    for i in 1..=250i64 {
        let body = "walrus ".repeat((i % 7 + 1) as usize);
        add(state, i, &body, 1_700_000_000 + i * 60);
    }
}

#[tokio::test]
async fn pages_come_from_a_snapshot() {
    let (app, state) = ctx();
    fill(&state);
    let (_, all) = get(&app, "/search?q=walrus&limit=1000").await;
    let all = thrids(&all);
    assert_eq!(all.len(), 250);

    let (st, p1) = get(&app, "/search?q=walrus").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(thrids(&p1), all[..100]);
    let t1 = tail(&p1).expect("tail");
    assert!(
        t1.contains("snap=") && t1.contains("n=100") && !t1.contains("offset="),
        "{t1}"
    );

    // Own removals (one row on page 1, one on page 2) and new, top-ranked mail.
    state
        .db
        .with_conn(|c| {
            email_server::db::trash::trash(c, all[3])?;
            email_server::db::trash::trash(c, all[150])?;
            Ok(())
        })
        .unwrap();
    add(&state, 900, &"walrus ".repeat(20), 1_800_000_000);

    let (_, p2) = get(&app, &t1).await;
    let want: Vec<i64> = all[100..200]
        .iter()
        .copied()
        .filter(|t| *t != all[150])
        .collect();
    assert_eq!(
        thrids(&p2),
        want,
        "no repeat, no skip, trashed row gone, new mail not inserted"
    );
    let t2 = tail(&p2).expect("tail 2");
    assert!(t2.contains("n=200"), "{t2}");
    let (_, p3) = get(&app, &t2).await;
    assert_eq!(thrids(&p3), all[200..]);
    assert!(tail(&p3).is_none());
}

#[tokio::test]
async fn unknown_snapshot_falls_back_to_a_fresh_ranking() {
    let (app, state) = ctx();
    fill(&state);
    let (_, all) = get(&app, "/search?q=walrus&limit=1000").await;
    let all = thrids(&all);
    // Unknown key on page 1 (n = 0) ranks anew.
    let (st, p) = get(&app, "/search?q=walrus&snap=00ff&n=0").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(thrids(&p), all[..100]);
    // A snapshot of another query is not reused.
    let (_, p1) = get(&app, "/search?q=walrus").await;
    let t = tail(&p1).unwrap().replace("q=walrus", "q=subject");
    let (_, p) = get(&app, &t).await;
    assert!(thrids(&p).is_empty(), "stale tail: no rows");
}

async fn get_full(app: &Router, uri: &str) -> (StatusCode, Option<String>, String) {
    let req = Request::get(uri)
        .header(header::COOKIE, common::cookie())
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let h = res
        .headers()
        .get("hx-trigger")
        .map(|v| v.to_str().unwrap().to_string());
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, h, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn unknown_or_expired_tail_is_stale() {
    let (app, state) = ctx();
    fill(&state);
    let (st, h, b) = get_full(&app, "/search?q=walrus&snap=00ff&n=100").await;
    assert_eq!(
        (st, h.as_deref(), b.as_str()),
        (StatusCode::OK, Some("list-stale"), "")
    );
    // Expired: last use older than 24 h.
    let (_, p1) = get(&app, "/search?q=walrus").await;
    let t1 = tail(&p1).unwrap();
    state
        .db
        .with_conn(|c| {
            c.execute("UPDATE search_snaps SET at = at - 90000", [])?;
            Ok(())
        })
        .unwrap();
    let (_, h, b) = get_full(&app, &t1).await;
    assert_eq!((h.as_deref(), b.as_str()), (Some("list-stale"), ""));
}

#[test]
fn snapshot_survives_reopening_the_database() {
    use email_server::db::{search_query, search_snap};
    let path = std::env::temp_dir().join(format!("snap-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let q = search_query::parse("walrus");
    let me: Vec<String> = Vec::new();
    let now = 1_800_000_000;
    let (key, first) = {
        let db = Db::open(&path).unwrap();
        for i in 1..=250i64 {
            let body = "walrus ".repeat((i % 7 + 1) as usize);
            db.with_conn(|c| {
                let m = NewMessage {
                    gm_msgid: i,
                    gm_thrid: i,
                    imap_uid: i as u32,
                    message_id_header: format!("<m{i}@x>"),
                    from_addr: format!("s{i}@x.com"),
                    subject: format!("subject {i}"),
                    body_text: body.clone(),
                    received_at: 1_700_000_000 + i * 60,
                    ..Default::default()
                };
                upsert_message(c, &m, Container::Done)?;
                Ok(())
            })
            .unwrap();
        }
        db.with_conn(|c| {
            let p = search_snap::page(c, "walrus", &q, &me, now, "", 0, 100)?;
            let ids: Vec<i64> = p.hits.iter().map(|h| h.thread.gm_thrid).collect();
            Ok((p.key, ids))
        })
        .unwrap()
    };
    let db = Db::open(&path).unwrap();
    let rest = db
        .with_conn(|c| {
            // New top-ranked mail after the "restart" must not shift the tail.
            let m = NewMessage {
                gm_msgid: 900,
                gm_thrid: 900,
                imap_uid: 900,
                message_id_header: "<m900@x>".into(),
                from_addr: "s900@x.com".into(),
                subject: "subject 900".into(),
                body_text: "walrus ".repeat(30),
                received_at: 1_800_000_000,
                ..Default::default()
            };
            upsert_message(c, &m, Container::Done)?;
            let p = search_snap::page(c, "walrus", &q, &me, now + 5, &key, 100, 100)?;
            assert!(!p.stale);
            Ok(p.hits
                .iter()
                .map(|h| h.thread.gm_thrid)
                .collect::<Vec<i64>>())
        })
        .unwrap();
    let all = {
        let (_, p) = (
            0,
            db.with_conn(|c| {
                let k = search_snap::page(c, "walrus", &q, &me, now, &key, 0, 1000)?;
                Ok(k.hits
                    .iter()
                    .map(|h| h.thread.gm_thrid)
                    .collect::<Vec<i64>>())
            })
            .unwrap(),
        );
        p
    };
    assert_eq!(first, all[..100]);
    assert_eq!(rest, all[100..200]);
    assert!(!rest.contains(&900) || all.contains(&900));
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn snapshot_grows_past_its_first_size() {
    let (app, state) = ctx();
    for i in 1..=1300i64 {
        add(&state, i, "walrus", 1_700_000_000 + i * 60);
    }
    let mut url = "/search?q=walrus".to_string();
    let mut seen = Vec::new();
    for _ in 0..20 {
        let (_, h) = get(&app, &url).await;
        seen.extend(thrids(&h));
        match tail(&h) {
            Some(t) => url = t,
            None => break,
        }
    }
    let mut s = seen.clone();
    s.sort();
    s.dedup();
    assert_eq!((seen.len(), s.len()), (1300, 1300));
}
