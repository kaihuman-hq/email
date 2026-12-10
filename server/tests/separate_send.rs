//! "Send separately": `POST /send` with `separate=1` and N To addresses queues N independent
//! mails (one recipient each, own Message-ID) in one transaction; the toast's undo cancels all.

mod common;
use common::{cookie, router};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix, outbox_attachments};
use email_server::sender::{OutgoingEmail, SenderRegistry};
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
[providers.cf]
type = "cloudflare"
account_id = "a"
api_token_env = "X"
[[identities]]
email = "me@a.com"
name = "Me"
provider = "cf"
default = true
"#;

struct Ctx {
    app: Router,
    state: AppState,
    _rx: mpsc::Receiver<email_server::imap::ImapCommand>,
}

fn ctx() -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, rx) = mpsc::channel(64);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: 1,
                gm_thrid: 1,
                imap_uid: 1,
                message_id_header: "<m1@x>".into(),
                from_addr: "a@x.com".into(),
                subject: "hi".into(),
                body_text: "hello".into(),
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000,
                ..Default::default()
            };
            upsert_message(conn, &m, Container::NeedsAnswer)?;
            Ok(())
        })
        .unwrap();
    Ctx {
        app: router(state.clone()),
        state,
        _rx: rx,
    }
}

async fn req(app: &Router, method: &str, uri: &str, body: &str) -> (StatusCode, String) {
    let r = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, cookie())
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(r).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

/// (id, payload, send_at, batch_id) of every outbox row, by insert order.
fn rows(s: &AppState) -> Vec<(String, OutgoingEmail, i64, Option<String>)> {
    s.db.with_conn(|c| {
        let mut st =
            c.prepare("SELECT id, payload_json, send_at, batch_id FROM outbox ORDER BY rowid")?;
        let v = st
            .query_map([], |r| {
                let p: String = r.get(1)?;
                Ok((
                    r.get(0)?,
                    serde_json::from_str(&p).unwrap(),
                    r.get(2)?,
                    r.get(3)?,
                ))
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    })
    .unwrap()
}

fn count(s: &AppState, sql: &str) -> i64 {
    let sql = sql.to_string();
    s.db.with_conn(move |c| Ok(c.query_row(&sql, [], |r| r.get(0))?))
        .unwrap()
}

fn outbox_id_in(html: &str) -> String {
    let k = "data-outbox-id=\"";
    let i = html.find(k).expect("toast with outbox id") + k.len();
    html[i..].split('"').next().unwrap().to_string()
}

const THREE: &str = "to=a%40x.com%2C+b%40y.com%2C+c%40z.com&subject=Hello&body=Hi+there";

#[tokio::test]
async fn three_recipients_make_three_rows_and_undo_cancels_all() {
    let c = ctx();
    let (st, h) = req(&c.app, "POST", "/send", &format!("{THREE}&separate=1")).await;
    assert_eq!(st, StatusCode::OK, "{h}");
    let r = rows(&c.state);
    assert_eq!(r.len(), 3);
    let tos: Vec<_> = r.iter().map(|x| x.1.to.clone()).collect();
    assert_eq!(tos, [vec!["a@x.com"], vec!["b@y.com"], vec!["c@z.com"]]);
    let mut mids: Vec<_> = r.iter().map(|x| x.1.message_id.clone()).collect();
    mids.sort();
    mids.dedup();
    assert_eq!(mids.len(), 3, "own Message-ID per copy");
    for x in &r {
        assert_eq!(x.1.subject, "Hello");
        assert_eq!(x.1.text, r[0].1.text);
        assert!(x.1.cc.is_empty() && x.1.bcc.is_empty());
        assert!(x.1.in_reply_to.is_none() && x.1.references.is_empty());
        assert_eq!(x.2, r[0].2);
        assert!(x.3.is_some());
        assert_eq!(x.3, r[0].3, "one batch");
    }
    // The toast's undo id is the batch: cancelling it removes every copy.
    let id = outbox_id_in(&h);
    assert_eq!(Some(id.clone()), r[0].3);
    let (st, h) = req(&c.app, "DELETE", &format!("/outbox/{id}"), "").await;
    assert_eq!(st, StatusCode::OK, "{h}");
    assert_eq!(count(&c.state, "SELECT count(*) FROM outbox"), 0);
}

#[tokio::test]
async fn every_copy_carries_the_files_and_undo_releases_them_once() {
    let c = ctx();
    let f = c
        .state
        .db
        .with_conn(|conn| {
            outbox_attachments::insert_pending(conn, "a.pdf", "application/pdf", b"PDF", now_unix())
        })
        .unwrap();
    let body = format!("{THREE}&separate=1&atts={}", f.id);
    let (st, h) = req(&c.app, "POST", "/send", &body).await;
    assert_eq!(st, StatusCode::OK, "{h}");
    for (id, ..) in rows(&c.state) {
        let files = c
            .state
            .db
            .with_conn(move |conn| outbox_attachments::load(conn, &id))
            .unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].data, b"PDF");
    }
    let (st, _) = req(
        &c.app,
        "DELETE",
        &format!("/outbox/{}", outbox_id_in(&h)),
        "",
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        count(&c.state, "SELECT count(*) FROM outbox_attachments"),
        1
    );
    assert_eq!(
        count(
            &c.state,
            "SELECT count(*) FROM outbox_attachments WHERE outbox_id IS NULL"
        ),
        1,
        "the upload is pending again, copies are gone"
    );
}

#[tokio::test]
async fn only_new_mail_and_no_cc_or_bcc() {
    let c = ctx();
    for (extra, msg) in [
        ("&thread=1", "send separately is only for new mail"),
        ("&mode=reply", "send separately is only for new mail"),
        ("&mode=all", "send separately is only for new mail"),
        ("&mode=forward", "send separately is only for new mail"),
        ("&resend=x", "send separately is only for new mail"),
        ("&cc=d%40w.com", "send separately cannot use Cc or Bcc"),
        ("&bcc=d%40w.com", "send separately cannot use Cc or Bcc"),
    ] {
        let (st, h) = req(
            &c.app,
            "POST",
            "/send",
            &format!("{THREE}&separate=1{extra}"),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{extra}");
        assert!(h.contains(msg), "{extra}: {h}");
    }
    assert_eq!(count(&c.state, "SELECT count(*) FROM outbox"), 0);
}

#[tokio::test]
async fn one_recipient_or_flag_off_sends_one_mail() {
    let c = ctx();
    let (st, _) = req(
        &c.app,
        "POST",
        "/send",
        "to=a%40x.com&subject=S&body=b&separate=1",
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = req(&c.app, "POST", "/send", &format!("{THREE}&separate=0")).await;
    assert_eq!(st, StatusCode::OK);
    let r = rows(&c.state);
    assert_eq!(r.len(), 2);
    assert_eq!(r[1].1.to.len(), 3);
    assert!(r.iter().all(|x| x.3.is_none()));
}

#[tokio::test]
async fn duplicate_addresses_get_one_copy() {
    let c = ctx();
    let body = "to=a%40x.com%2C+A%40X.com%2C+b%40y.com&subject=S&body=b&separate=1";
    let (st, _) = req(&c.app, "POST", "/send", body).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(rows(&c.state).len(), 2);
}

#[tokio::test]
async fn send_later_rows_cancel_one_at_a_time_from_the_scheduled_list() {
    let c = ctx();
    let at = now_unix() + 86_400;
    let (st, _) = req(
        &c.app,
        "POST",
        "/send",
        &format!("{THREE}&separate=1&send_at={at}"),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let r = rows(&c.state);
    assert_eq!(r.len(), 3);
    assert!(r.iter().all(|x| x.2 == at));
    // The scheduled list shows one row per recipient.
    let (st, h) = req(&c.app, "GET", "/outbox/scheduled", "").await;
    assert_eq!(st, StatusCode::OK);
    for a in ["a@x.com", "b@y.com", "c@z.com"] {
        assert!(h.contains(a), "{a}");
    }
    // Cancel by row id (scheduled list) removes that copy only.
    let (st, _) = req(&c.app, "DELETE", &format!("/outbox/{}", r[1].0), "").await;
    assert_eq!(st, StatusCode::OK);
    let left: Vec<_> = rows(&c.state)
        .into_iter()
        .map(|x| x.1.to[0].clone())
        .collect();
    assert_eq!(left, ["a@x.com", "c@z.com"]);
}

/// Cost guard: 4 recipients x 4 files of 4 MB and a new project answer fast (no per-row byte
/// copies of the uploads).
#[tokio::test]
async fn four_recipients_with_big_files_answer_fast() {
    let c = ctx();
    let big = vec![7u8; 4 * 1024 * 1024];
    let ids: Vec<String> = (0..4)
        .map(|i| {
            let big = big.clone();
            c.state
                .db
                .with_conn(move |conn| {
                    outbox_attachments::insert_pending(
                        conn,
                        &format!("p{i}.jpg"),
                        "image/jpeg",
                        &big,
                        now_unix(),
                    )
                })
                .unwrap()
                .id
        })
        .collect();
    let body = format!(
        "to=a%40x.com%2C+b%40y.com%2C+c%40z.com%2C+d%40w.com&subject=Hi&body=Hi&separate=1&project=Pro&create_project=1&atts={}",
        ids.join("%2C")
    );
    let t = std::time::Instant::now();
    let (st, h) = req(&c.app, "POST", "/send", &body).await;
    let ms = t.elapsed().as_millis();
    eprintln!("SEND_MS {ms}");
    assert_eq!(st, StatusCode::OK, "{h}");
    assert!(ms < 300, "/send took {ms} ms");
    // every copy still has all four files
    for (id, ..) in rows(&c.state) {
        let n = c
            .state
            .db
            .with_conn(move |conn| outbox_attachments::load(conn, &id))
            .unwrap()
            .len();
        assert_eq!(n, 4);
    }
    // undo releases the originals once and drops the rest
    let (st, _) = req(
        &c.app,
        "DELETE",
        &format!("/outbox/{}", outbox_id_in(&h)),
        "",
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        count(&c.state, "SELECT count(*) FROM outbox_attachments"),
        4
    );
}

/// Copies share the bytes; sending (deleting) the first row hands them on, so the rest still
/// carry every file.
#[tokio::test]
async fn deleting_the_holder_row_keeps_the_other_copies_complete() {
    let c = ctx();
    let f = c
        .state
        .db
        .with_conn(|conn| {
            outbox_attachments::insert_pending(conn, "a.pdf", "application/pdf", b"PDF", now_unix())
        })
        .unwrap();
    let (st, _) = req(
        &c.app,
        "POST",
        "/send",
        &format!("{THREE}&separate=1&atts={}", f.id),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let ids: Vec<String> = rows(&c.state).into_iter().map(|r| r.0).collect();
    assert_eq!(
        count(&c.state, "SELECT sum(length(data)) FROM outbox_attachments"),
        3,
        "bytes stored once"
    );
    for id in &ids {
        let del = id.clone();
        c.state
            .db
            .with_conn(move |conn| outbox_attachments::delete_for_outbox(conn, &del))
            .unwrap();
        // the remaining rows still read the file
        for rest in ids.iter().skip_while(|x| **x != *id).skip(1) {
            let r = rest.clone();
            let l = c
                .state
                .db
                .with_conn(move |conn| outbox_attachments::load(conn, &r))
                .unwrap();
            assert_eq!(l[0].data, b"PDF");
        }
    }
}
