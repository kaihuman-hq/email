//! v21 WP-E: failed sends keep their files until Discard, "Edit and resend" reopens compose
//! with the same fields and files, and delivered mail that Gmail would not file in Sent is
//! listed as "Sent, but not filed" with Retry (never re-sent).

mod common;
use common::{cookie, router};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix, outbox, outbox_attachments};
use email_server::sender::{
    EmailSender, OutgoingEmail, SendError, SendResult, SenderRegistry, worker,
};
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
[providers.rs]
type = "resend"
api_key_env = "Y"
[[identities]]
email = "me@a.com"
name = "Me"
provider = "rs"
default = true
[[identities]]
email = "me@b.com"
name = "Me B"
provider = "rs"
"#;

/// Provider that refuses every mail for good and counts the calls.
struct Refuse(Arc<AtomicUsize>);
#[async_trait::async_trait]
impl EmailSender for Refuse {
    async fn send(&self, _: &OutgoingEmail) -> Result<SendResult, SendError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(SendError::Permanent("422 invalid recipient".into()))
    }
}

struct Ctx {
    app: Router,
    state: AppState,
    calls: Arc<AtomicUsize>,
}

fn ctx() -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, mut rx) = mpsc::channel(64);
    tokio::spawn(async move {
        while let Some(cmd) = rx.recv().await {
            if let email_server::imap::ImapCommand::AppendSent { ack: Some(ack), .. } = cmd {
                let _ = ack.send(Ok(()));
            }
        }
    });
    let calls = Arc::new(AtomicUsize::new(0));
    let mut reg = SenderRegistry::new(cfg.identities.clone());
    reg.insert("rs", Arc::new(Refuse(calls.clone())));
    let state = AppState {
        senders: Arc::new(reg),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    Ctx {
        app: router(state.clone()),
        state,
        calls,
    }
}

async fn call(app: &Router, mut req: Request<Body>) -> (StatusCode, String) {
    req.headers_mut()
        .insert(header::COOKIE, cookie().parse().unwrap());
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned())
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

fn form(method: &str, uri: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Value of the first `name="<name>"` input in `html`.
fn input_value(html: &str, name: &str) -> String {
    let at = html
        .find(&format!("name=\"{name}\""))
        .unwrap_or_else(|| panic!("no {name}: {html}"));
    let rest = &html[at..];
    let end = rest.find('>').unwrap();
    let tag = &rest[..end];
    let v = tag.find("value=\"").map_or("", |i| &tag[i + 7..]);
    v.split('"').next().unwrap_or("").to_string()
}

fn file_count(c: &Ctx, outbox_id: &str) -> usize {
    let id = outbox_id.to_string();
    c.state
        .db
        .with_conn(move |x| outbox_attachments::load(x, &id))
        .unwrap()
        .len()
}

fn files_total(c: &Ctx) -> i64 {
    c.state
        .db
        .with_conn(
            |x| Ok(x.query_row("SELECT count(*) FROM outbox_attachments", [], |r| r.get(0))?),
        )
        .unwrap()
}

/// A send with one file, refused by the provider through the real worker: the failed id.
async fn failed_send(c: &Ctx) -> String {
    let (st, body) = call(
        &c.app,
        Request::post("/uploads?name=plan.pdf")
            .header(header::CONTENT_TYPE, "application/pdf")
            .body(Body::from(b"%PDF-1.4 plan".to_vec()))
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    let up = v["id"].as_str().unwrap().to_string();
    let send = format!(
        "from=me%40b.com&to=ann%40x.example&cc=bo%40x.example&bcc=cy%40x.example&subject={}&body={}&atts={up}",
        enc("Plan <v2> & notes"),
        enc("Hi Ann,\n\nthe \"plan\" is attached <b>.\n")
    );
    let (st, html) = call(&c.app, form("POST", "/send", &send)).await;
    assert_eq!(st, StatusCode::OK, "{html}");
    worker::tick(&c.state, now_unix() + 60, Duration::from_millis(200))
        .await
        .unwrap();
    let failed = c.state.db.with_conn(|x| outbox::list_failed(x)).unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(c.calls.load(Ordering::SeqCst), 1);
    failed[0].id.clone()
}

#[tokio::test]
async fn failed_send_keeps_attachments_and_offers_edit_and_resend() {
    let c = ctx();
    let id = failed_send(&c).await;
    assert_eq!(file_count(&c, &id), 1, "files stay with the failed row");
    let (st, page) = call(&c.app, get("/outbox/scheduled")).await;
    assert_eq!(st, StatusCode::OK);
    assert!(page.contains("Edit and resend"), "{page}");
    assert!(
        page.contains(&format!("hx-get=\"/outbox/{id}/resend\"")),
        "{page}"
    );
    assert!(page.contains("plan.pdf"), "the file is named: {page}");
}

#[tokio::test]
async fn resend_page_has_the_same_fields_and_files() {
    let c = ctx();
    let id = failed_send(&c).await;
    let (st, html) = call(&c.app, get(&format!("/outbox/{id}/resend"))).await;
    assert_eq!(st, StatusCode::OK, "{html}");
    assert!(html.contains("id=\"compose\" hx-post=\"/send\""), "{html}");
    assert!(
        html.contains("<option value=\"me@b.com\" selected"),
        "same From: {html}"
    );
    assert_eq!(input_value(&html, "to"), "ann@x.example");
    assert_eq!(input_value(&html, "cc"), "bo@x.example");
    assert_eq!(input_value(&html, "bcc"), "cy@x.example");
    assert_eq!(input_value(&html, "subject"), "Plan &lt;v2&gt; &amp; notes");
    assert!(
        html.contains("Hi Ann,\n\nthe &quot;plan&quot; is attached &lt;b&gt;."),
        "body, escaped: {html}"
    );
    assert!(!html.contains("<b>."), "never raw: {html}");
    assert_eq!(input_value(&html, "resend"), id);
    assert!(!html.contains("resend_atts"), "no copies: {html}");
    assert!(html.contains("plan.pdf"), "file chip: {html}");
    // Opening it (twice) copies nothing: the failed row keeps its one file.
    call(&c.app, get(&format!("/outbox/{id}/resend"))).await;
    assert_eq!(file_count(&c, &id), 1);
    assert_eq!(files_total(&c), 1, "no pending copies");

    let (st, _) = call(&c.app, get("/outbox/nope/resend")).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn queueing_the_resend_removes_the_failed_row_and_its_files() {
    let c = ctx();
    let id = failed_send(&c).await;
    let body =
        format!("from=me%40b.com&to=ann%40y.example&subject=Plan&body=fixed&atts=&resend={id}");
    let (st, toast) = call(&c.app, form("POST", "/send", &body)).await;
    assert_eq!(st, StatusCode::OK, "{toast}");
    let at = toast.find("data-outbox-id=\"").unwrap() + 16;
    let new_id = toast[at..].split('"').next().unwrap().to_string();
    let id2 = id.clone();
    assert!(
        c.state
            .db
            .with_conn(move |x| outbox::get(x, &id2))
            .unwrap()
            .is_none(),
        "failed row gone"
    );
    assert_eq!(file_count(&c, &id), 0);
    assert_eq!(file_count(&c, &new_id), 1, "the new mail carries the file");
    assert_eq!(files_total(&c), 1);
    let (_, page) = call(&c.app, get("/outbox/scheduled")).await;
    assert!(!page.contains("Send failed"), "{page}");
}

#[tokio::test]
async fn undo_of_a_resend_puts_the_failed_row_and_its_files_back() {
    let c = ctx();
    let id = failed_send(&c).await;
    let body =
        format!("from=me%40b.com&to=ann%40y.example&subject=Plan&body=fixed&atts=&resend={id}");
    let (st, toast) = call(&c.app, form("POST", "/send", &body)).await;
    assert_eq!(st, StatusCode::OK, "{toast}");
    let at = toast.find("data-outbox-id=\"").unwrap() + 16;
    let new_id = toast[at..].split('"').next().unwrap().to_string();
    // Undo: the failed mail is back (listed, with its file), nothing pending is left over.
    let (st, _) = call(&c.app, form("DELETE", &format!("/outbox/{new_id}"), "")).await;
    assert_eq!(st, StatusCode::OK);
    let failed = c.state.db.with_conn(|x| outbox::list_failed(x)).unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].id, id);
    assert_eq!(file_count(&c, &id), 1, "the file is back on the failed row");
    assert_eq!(files_total(&c), 1);
    // The form put back by undo still carries `resend=<id>`: sending again works.
    let (st, toast) = call(&c.app, form("POST", "/send", &body)).await;
    assert_eq!(st, StatusCode::OK, "{toast}");
    let at = toast.find("data-outbox-id=\"").unwrap() + 16;
    let again = toast[at..].split('"').next().unwrap().to_string();
    assert_eq!(file_count(&c, &again), 1);
    assert!(
        c.state
            .db
            .with_conn(|x| outbox::list_failed(x))
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn discard_deletes_the_files() {
    let c = ctx();
    let id = failed_send(&c).await;
    assert_eq!(files_total(&c), 1);
    let (st, _) = call(&c.app, form("DELETE", &format!("/outbox/{id}/failed"), "")).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(files_total(&c), 0, "deleted, not released to pending");
}

#[tokio::test]
async fn resend_keeps_the_thread_without_quoting_twice() {
    let c = ctx();
    c.state
        .db
        .with_conn(|x| {
            let m = NewMessage {
                gm_msgid: 7,
                gm_thrid: 7,
                imap_uid: 7,
                message_id_header: "<m7@x.example>".into(),
                from_addr: "ann@x.example".into(),
                to_addrs: vec!["me@a.com".into()],
                subject: "Lunch".into(),
                body_text: "Lunch on Friday?".into(),
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000,
                ..Default::default()
            };
            upsert_message(x, &m, Container::NeedsAnswer)?;
            let mail = OutgoingEmail {
                from: "me@a.com".into(),
                to: vec!["ann@x.example".into()],
                subject: "Re: Lunch".into(),
                text: "Yes!\n\n> Lunch on Friday?".into(),
                in_reply_to: Some("<m7@x.example>".into()),
                ..Default::default()
            };
            let id = outbox::enqueue(x, "me@a.com", &serde_json::to_string(&mail)?, 0)?;
            outbox::mark_failed(x, &id, "422")?;
            Ok(())
        })
        .unwrap();
    let id = c.state.db.with_conn(|x| outbox::list_failed(x)).unwrap()[0]
        .id
        .clone();
    let (_, html) = call(&c.app, get(&format!("/outbox/{id}/resend"))).await;
    assert_eq!(input_value(&html, "thread"), "7", "{html}");
    assert_eq!(input_value(&html, "quote"), "none", "{html}");
}

#[tokio::test]
async fn not_filed_row_is_listed_and_retry_refiles_it() {
    let c = ctx();
    let mail = OutgoingEmail {
        from: "me@a.com".into(),
        to: vec!["dee@x.example".into()],
        subject: "Invoice 42".into(),
        ..Default::default()
    };
    let payload = serde_json::to_string(&mail).unwrap();
    let id = c
        .state
        .db
        .with_conn(move |x| {
            let id = outbox::enqueue(x, "me@a.com", &payload, 0)?;
            outbox::claim_due(x, i64::MAX, 1)?;
            for _ in 0..outbox::MAX_APPEND_TRIES {
                outbox::mark_append_failed(x, &id, "APPEND timed out", 0)?;
            }
            Ok(id)
        })
        .unwrap();
    assert_eq!(
        c.state.db.with_conn(|x| outbox::count_failed(x)).unwrap(),
        1,
        "sidebar Send failed counts it"
    );
    let (_, page) = call(&c.app, get("/outbox/scheduled")).await;
    assert!(page.contains("Sent, but not filed in Gmail"), "{page}");
    assert!(page.contains("Invoice 42"), "{page}");
    assert!(
        page.contains(&format!("hx-post=\"/outbox/{id}/refile\"")),
        "{page}"
    );
    let (st, page) = call(&c.app, form("POST", &format!("/outbox/{id}/refile"), "")).await;
    assert_eq!(st, StatusCode::OK, "{page}");
    assert!(!page.contains("Sent, but not filed"), "{page}");
    // Retry runs at once (no worker tick): the row ends up filed.
    let mut left = 1;
    for _ in 0..30 {
        left = c
            .state
            .db
            .with_conn(|x| outbox::list_append_due(x, now_unix() + 1))
            .unwrap()
            .len();
        if left == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(left, 0, "refile filed it without a worker tick");
    let (_, page) = call(&c.app, get("/outbox/scheduled")).await;
    assert!(!page.contains("Sent, but not filed"), "{page}");
    assert_eq!(c.calls.load(Ordering::SeqCst), 0, "never re-sent");
    let (st, _) = call(&c.app, form("POST", "/outbox/nope/refile", "")).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn resend_of_a_discarded_row_is_refused_and_queues_nothing() {
    let c = ctx();
    let id = failed_send(&c).await;
    call(&c.app, form("DELETE", &format!("/outbox/{id}/failed"), "")).await;
    let body =
        format!("from=me%40b.com&to=ann%40y.example&subject=Plan&body=fixed&atts=&resend={id}");
    let (st, msg) = call(&c.app, form("POST", "/send", &body)).await;
    assert_eq!(st, StatusCode::CONFLICT, "{msg}");
    let rows: i64 = c
        .state
        .db
        .with_conn(|x| Ok(x.query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(rows, 0, "nothing queued");
}

fn seed_thread_and_send_failing(c: &Ctx) {
    c.state
        .db
        .with_conn(|x| {
            let m = NewMessage {
                gm_msgid: 9,
                gm_thrid: 9,
                imap_uid: 9,
                message_id_header: "<m9@x.example>".into(),
                from_addr: "ann@x.example".into(),
                subject: "Hi".into(),
                body_text: "hello".into(),
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000,
                ..Default::default()
            };
            upsert_message(x, &m, Container::NeedsAnswer)?;
            Ok(())
        })
        .unwrap();
}

fn container_of(c: &Ctx) -> String {
    c.state
        .db
        .with_conn(|x| {
            Ok(email_server::db::threads::get_thread(x, 9)?
                .unwrap()
                .container)
        })
        .unwrap()
}

async fn send_after_done_and_fail(c: &Ctx) -> String {
    seed_thread_and_send_failing(c);
    let (st, h) = call(
        &c.app,
        form(
            "POST",
            "/send",
            "to=ann%40x.example&subject=Re&body=ok&thread=9&after=done",
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{h}");
    assert_eq!(container_of(c), "done");
    worker::tick(&c.state, now_unix() + 60, Duration::from_millis(200))
        .await
        .unwrap();
    let failed = c.state.db.with_conn(|x| outbox::list_failed(x)).unwrap();
    assert_eq!(failed.len(), 1);
    failed[0].id.clone()
}

#[tokio::test]
async fn discarding_a_failed_send_moves_the_thread_back() {
    let c = ctx();
    let id = send_after_done_and_fail(&c).await;
    let (st, _) = call(&c.app, form("DELETE", &format!("/outbox/{id}/failed"), "")).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(container_of(&c), "needs-answer");
    let keys: i64 = c
        .state
        .db
        .with_conn(|x| {
            Ok(x.query_row(
                "SELECT count(*) FROM app_kv WHERE key LIKE 'after_send:%'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(keys, 0);
}

#[tokio::test]
async fn discarding_a_failed_send_leaves_a_thread_that_moved_on() {
    let c = ctx();
    let id = send_after_done_and_fail(&c).await;
    c.state
        .db
        .with_conn(|x| {
            email_server::db::threads::set_container(x, 9, Container::Feed)?;
            Ok(())
        })
        .unwrap();
    let (st, _) = call(&c.app, form("DELETE", &format!("/outbox/{id}/failed"), "")).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(container_of(&c), "feed");
}

/// fix WP-2: a file of the failed mail can be removed in the resend form (`resend_drop`); an
/// undo of the resend gives it back to the failed row.
#[tokio::test]
async fn resend_can_drop_a_file_and_undo_gives_it_back() {
    let c = ctx();
    let id = failed_send(&c).await;
    let (_, page) = call(&c.app, get(&format!("/outbox/{id}/resend"))).await;
    let fid = c
        .state
        .db
        .with_conn({
            let id = id.clone();
            move |x| email_server::db::outbox_attachments::list(x, &id)
        })
        .unwrap()[0]
        .id
        .clone();
    assert!(page.contains("name=\"resend_drop\""), "{page}");
    assert!(
        page.contains(&format!("data-resend-file=\"{fid}\"")),
        "{page}"
    );
    let body = format!(
        "from=me%40b.com&to=ann%40y.example&subject=Plan&body=fixed&atts=&resend={id}&resend_drop={fid}"
    );
    let (st, toast) = call(&c.app, form("POST", "/send", &body)).await;
    assert_eq!(st, StatusCode::OK, "{toast}");
    let at = toast.find("data-outbox-id=\"").unwrap() + 16;
    let new_id = toast[at..].split('"').next().unwrap().to_string();
    assert_eq!(file_count(&c, &new_id), 0, "the removed file is not sent");
    let (st, _) = call(&c.app, form("DELETE", &format!("/outbox/{new_id}"), "")).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        file_count(&c, &id),
        1,
        "undo: the file is back on the failed row"
    );
    // Resend again without the file and let it stay queued; the next send drops the left-over.
    let (_, toast) = call(&c.app, form("POST", "/send", &body)).await;
    let at = toast.find("data-outbox-id=\"").unwrap() + 16;
    let new_id = toast[at..].split('"').next().unwrap().to_string();
    let n2 = new_id.clone();
    c.state
        .db
        .with_conn(move |x| {
            x.execute("UPDATE outbox SET status = 'sent' WHERE id = ?1", [&n2])?;
            x.execute(
                "INSERT INTO outbox (id, from_identity, payload_json, send_at, status)
                 VALUES ('f2', 'me@b.com', '{}', 0, 'failed')",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    let body2 = "from=me%40b.com&to=ann%40y.example&subject=Plan&body=x&atts=&resend=f2";
    call(&c.app, form("POST", "/send", body2)).await;
    assert_eq!(
        file_count(&c, &id),
        0,
        "left-over of a finished resend is deleted"
    );
}

/// Projects: the resend form has the compose "Project" row with the failed row's pending
/// project preselected (no project: "No project").
#[tokio::test]
async fn resend_form_preselects_the_failed_rows_project() {
    let c = ctx();
    let (st, b) = call(&c.app, form("POST", "/projects", "name=Acme")).await;
    assert!(st.is_success(), "{b}");
    call(&c.app, form("POST", "/projects", "name=Beta")).await;
    let send = "from=me%40b.com&to=ann%40x.example&subject=Hi&body=Hello&project=Acme";
    let (st, html) = call(&c.app, form("POST", "/send", send)).await;
    assert_eq!(st, StatusCode::OK, "{html}");
    worker::tick(&c.state, now_unix() + 60, Duration::from_millis(200))
        .await
        .unwrap();
    let failed = c.state.db.with_conn(|x| outbox::list_failed(x)).unwrap();
    let id = failed[0].id.clone();
    let (st, html) = call(&c.app, get(&format!("/outbox/{id}/resend"))).await;
    assert_eq!(st, StatusCode::OK, "{html}");
    assert!(html.contains("cf-project"), "project row: {html}");
    assert!(html.contains("<option value=\"Acme\" selected"), "{html}");
    assert!(!html.contains("<option value=\"Beta\" selected"), "{html}");

    // Without a project the row is there with "No project".
    let c = ctx();
    call(&c.app, form("POST", "/projects", "name=Acme")).await;
    let id = failed_send(&c).await;
    let (_, html) = call(&c.app, get(&format!("/outbox/{id}/resend"))).await;
    assert!(html.contains("<option value=\"\" selected"), "{html}");
    assert!(!html.contains("<option value=\"Acme\" selected"), "{html}");
}
