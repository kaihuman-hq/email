//! Compose attachments (v17 WP-2): uploads, `POST /send` with `atts` / `fwd_drop`, limits,
//! undo, worker hand-off and the MIME round trip.

mod common;
use common::{cookie, router};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix, outbox, outbox_attachments};
use email_server::imap::{ImapCommand, parse};
use email_server::sender::{
    Attachment, EmailSender, OutgoingEmail, SendError, SendResult, SenderRegistry, build_mime,
    worker,
};
use email_server::web::AppState;
use http_body_util::BodyExt;
use mail_builder::MessageBuilder;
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
[providers.rs]
type = "resend"
api_key_env = "Y"
[[identities]]
email = "me@a.com"
name = "Me"
provider = "cf"
default = true
[[identities]]
email = "me@b.com"
name = "Me B"
provider = "rs"
"#;

const MB: usize = 1024 * 1024;

struct Fake(Arc<Mutex<Vec<OutgoingEmail>>>);
#[async_trait::async_trait]
impl EmailSender for Fake {
    fn saves_to_sent(&self) -> bool {
        true
    }
    async fn send(&self, e: &OutgoingEmail) -> Result<SendResult, SendError> {
        self.0.lock().unwrap().push(e.clone());
        Ok(SendResult {
            provider_id: "p".into(),
            message_id: e.message_id.clone(),
        })
    }
}

fn original() -> Vec<u8> {
    MessageBuilder::new()
        .from("a@x.example")
        .to("me@a.com")
        .subject("files")
        .text_body("see attached")
        .attachment("image/png", "pic.png", b"\x89PNG\r\n\x1a\nfake".to_vec())
        .attachment("application/pdf", "doc.pdf", b"%PDF-1.4\n".to_vec())
        .attachment("text/plain", "n.txt", b"notes".to_vec())
        .write_to_vec()
        .unwrap()
}

struct Ctx {
    app: Router,
    state: AppState,
    sent: Arc<Mutex<Vec<OutgoingEmail>>>,
}

fn ctx(fetch_ok: bool) -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(8);
    let (imap_tx, mut rx) = mpsc::channel(16);
    tokio::spawn(async move {
        while let Some(cmd) = rx.recv().await {
            if let ImapCommand::FetchRaw { ack, .. } = cmd {
                let _ = ack.send(if fetch_ok {
                    Ok(original())
                } else {
                    Err("imap offline".into())
                });
            }
        }
    });
    let sent = Arc::new(Mutex::new(Vec::new()));
    let mut reg = SenderRegistry::new(cfg.identities.clone());
    reg.insert("cf", Arc::new(Fake(sent.clone())));
    reg.insert("rs", Arc::new(Fake(sent.clone())));
    let state = AppState {
        senders: Arc::new(reg),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    state
        .db
        .with_conn(|c| {
            let m = NewMessage {
                gm_msgid: 5,
                gm_thrid: 5,
                imap_uid: 5,
                message_id_header: "<m5@x>".into(),
                from_addr: "a@x.example".into(),
                subject: "files".into(),
                body_text: "see attached".into(),
                has_attachments: true,
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000,
                ..Default::default()
            };
            upsert_message(c, &m, Container::NeedsAnswer)?;
            Ok(())
        })
        .unwrap();
    Ctx {
        app: router(state.clone()),
        state,
        sent,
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

async fn upload(app: &Router, name: &str, ctype: &str, data: Vec<u8>) -> (StatusCode, String) {
    let uri = format!("/uploads?name={}", name.replace(' ', "%20"));
    let req = Request::post(uri)
        .header(header::CONTENT_TYPE, ctype)
        .body(Body::from(data))
        .unwrap();
    call(app, req).await
}

fn id_of(body: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_else(|e| panic!("{e}: {body}"));
    v["id"].as_str().unwrap().to_string()
}

async fn send(app: &Router, body: &str) -> (StatusCode, String) {
    let req = Request::post("/send")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap();
    call(app, req).await
}

fn outbox_id(html: &str) -> String {
    let at = html.find("data-outbox-id=\"").expect(html) + 16;
    html[at..].split('"').next().unwrap().to_string()
}

fn files(c: &Ctx, id: &str) -> Vec<Attachment> {
    let id = id.to_string();
    c.state
        .db
        .with_conn(move |x| outbox_attachments::load(x, &id))
        .unwrap()
}

fn queued(c: &Ctx) -> i64 {
    c.state
        .db
        .with_conn(|x| Ok(x.query_row("SELECT count(*) FROM outbox", [], |r| r.get(0))?))
        .unwrap()
}

#[tokio::test]
async fn upload_returns_meta_sanitizes_the_name_and_rejects_empty() {
    let c = ctx(true);
    let (st, body) = upload(&c.app, "..%2Fevil%22.PNG", "Image/PNG", b"abc".to_vec()).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["name"], "_evil_.PNG");
    assert_eq!(v["size"], 3);
    assert_eq!(v["type"], "image/png");
    let (st, _) = upload(&c.app, "a.txt", "text/plain", vec![]).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = upload(&c.app, "a.bin", "", b"x".to_vec()).await;
    assert_eq!(st, StatusCode::OK, "missing type falls back");
    let no_session = Request::post("/uploads?name=a")
        .body(Body::from("x"))
        .unwrap();
    let res = c.app.clone().oneshot(no_session).await.unwrap();
    assert_ne!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn delete_removes_a_pending_upload_only() {
    let c = ctx(true);
    let (_, b) = upload(&c.app, "a.bin", "x/y", b"1".to_vec()).await;
    let id = id_of(&b);
    let (st, _) = call(
        &c.app,
        Request::delete(format!("/uploads/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = call(
        &c.app,
        Request::delete(format!("/uploads/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // A sent-with file is not deletable through the pending route.
    let (_, b) = upload(&c.app, "a.bin", "x/y", b"1".to_vec()).await;
    let id = id_of(&b);
    let (st, _) = send(&c.app, &format!("to=a%40x.com&subject=s&body=b&atts={id}")).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = call(
        &c.app,
        Request::delete(format!("/uploads/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn send_attaches_blobs_and_the_worker_hands_them_to_the_provider() {
    let c = ctx(true);
    let data: Vec<u8> = (0..=255u8).cycle().take(5000).collect();
    let (_, a) = upload(&c.app, "bin.dat", "application/octet-stream", data.clone()).await;
    let (_, b) = upload(&c.app, "n.txt", "text/plain", b"hello".to_vec()).await;
    let ids = format!("{},{}", id_of(&a), id_of(&b));
    let (st, html) = send(
        &c.app,
        &format!("from=me%40a.com&to=a%40x.com&subject=Hi&body=b&atts={ids}"),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{html}");
    let oid = outbox_id(&html);
    let f = files(&c, &oid);
    assert_eq!(f.len(), 2);
    assert_eq!((f[0].filename.as_str(), f[0].data.len()), ("bin.dat", 5000));
    // The payload itself carries no bytes.
    let row = c
        .state
        .db
        .with_conn(|x| outbox::get(x, &oid))
        .unwrap()
        .unwrap();
    assert!(
        !row.payload_json.contains("\"data\":[0"),
        "{}",
        row.payload_json
    );

    let n = worker::tick(&c.state, now_unix() + 60, Duration::from_millis(300))
        .await
        .unwrap();
    assert_eq!(n, 1);
    let sent = c.sent.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].attachments.len(), 2);
    assert_eq!(sent[0].attachments[0].data, data);
    drop(sent);
    assert!(files(&c, &oid).is_empty(), "blobs deleted once sent");
}

#[tokio::test]
async fn unknown_or_reused_ids_are_refused_and_nothing_is_queued() {
    let c = ctx(true);
    let (st, body) = send(&c.app, "to=a%40x.com&subject=s&body=b&atts=nope").await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
    let (_, a) = upload(&c.app, "a.bin", "x/y", b"1".to_vec()).await;
    let id = id_of(&a);
    let (st, _) = send(&c.app, &format!("to=a%40x.com&subject=s&body=b&atts={id}")).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send(&c.app, &format!("to=a%40x.com&subject=s&body=b&atts={id}")).await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "already attached to a queued mail"
    );
    assert_eq!(queued(&c), 1);
}

#[tokio::test]
async fn over_the_provider_limit_is_413_and_nothing_is_queued() {
    let c = ctx(true);
    // 26 MB: over Cloudflare's 25 MB, under Resend's 28 MB.
    let (st, a) = upload(&c.app, "big.bin", "x/y", vec![7u8; 26 * MB]).await;
    assert_eq!(st, StatusCode::OK);
    let id = id_of(&a);
    let (st, body) = send(
        &c.app,
        &format!("from=me%40a.com&to=a%40x.com&subject=s&body=b&atts={id}"),
    )
    .await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
    assert!(
        body.contains("26 MB") && body.contains("Cloudflare accepts up to 25 MB"),
        "{body}"
    );
    assert_eq!(queued(&c), 0);
    // The same file through the Resend identity is fine.
    let (st, body) = send(
        &c.app,
        &format!("from=me%40b.com&to=a%40x.com&subject=s&body=b&atts={id}"),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(queued(&c), 1);
}

#[tokio::test]
async fn upload_over_the_hard_cap_is_refused() {
    let c = ctx(true);
    let (st, _) = upload(&c.app, "huge.bin", "x/y", vec![0u8; 41 * MB]).await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn undo_releases_the_files_so_a_restored_compose_can_send_again() {
    let c = ctx(true);
    let (_, a) = upload(&c.app, "a.bin", "x/y", b"data".to_vec()).await;
    let id = id_of(&a);
    let (_, html) = send(&c.app, &format!("to=a%40x.com&subject=s&body=b&atts={id}")).await;
    let oid = outbox_id(&html);
    let (st, _) = call(
        &c.app,
        Request::delete(format!("/outbox/{oid}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(files(&c, &oid).is_empty());
    let (st, html) = send(&c.app, &format!("to=a%40x.com&subject=s&body=b&atts={id}")).await;
    assert_eq!(st, StatusCode::OK, "{html}");
    assert_eq!(files(&c, &outbox_id(&html)).len(), 1);
}

#[tokio::test]
async fn forward_re_attaches_the_original_minus_dropped_indices() {
    let c = ctx(true);
    let (_, a) = upload(&c.app, "mine.txt", "text/plain", b"mine".to_vec()).await;
    let body = format!(
        "to=a%40x.com&subject=Fwd&body=fyi&thread=5&mode=forward&fwd_drop=1&atts={}",
        id_of(&a)
    );
    let (st, html) = send(&c.app, &body).await;
    assert_eq!(st, StatusCode::OK, "{html}");
    let f = files(&c, &outbox_id(&html));
    let names: Vec<_> = f.iter().map(|x| x.filename.as_str()).collect();
    assert_eq!(
        names,
        ["mine.txt", "pic.png", "n.txt"],
        "doc.pdf (index 1) dropped"
    );
    assert_eq!(f[1].data, b"\x89PNG\r\n\x1a\nfake");
    // A plain reply never copies the original's files.
    let (_, html) = send(
        &c.app,
        "to=a%40x.com&subject=Re&body=ok&thread=5&mode=reply",
    )
    .await;
    assert!(files(&c, &outbox_id(&html)).is_empty());
}

#[tokio::test]
async fn forward_fetch_failure_is_a_clear_error_and_queues_nothing() {
    let c = ctx(false);
    let (st, body) = send(
        &c.app,
        "to=a%40x.com&subject=Fwd&body=x&thread=5&mode=forward",
    )
    .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(body.contains("attachments"), "{body}");
    assert_eq!(queued(&c), 0);
}

#[tokio::test]
async fn compose_form_lists_forwarded_attachments_and_provider_limits() {
    let c = ctx(true);
    c.state
        .db
        .with_conn(|x| {
            use email_server::imap::parse::AttachmentMeta;
            let m = |n: &str| AttachmentMeta {
                filename: n.into(),
                content_type: "application/pdf".into(),
                size: 2048,
                ..Default::default()
            };
            email_server::db::attachments::set(x, 5, &[m("a.pdf"), m("b.pdf")])
        })
        .unwrap();
    let (st, html) = call(
        &c.app,
        Request::get("/compose?thread=5&mode=forward")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(html.contains("data-att-limit=\"26214400\""), "{html}");
    assert!(html.contains("data-att-limit=\"29360128\""), "{html}");
    assert!(html.contains("data-att-provider=\"Resend\""), "{html}");
    assert!(html.contains("name=\"atts\"") && html.contains("name=\"fwd_drop\""));
    assert!(
        html.contains("data-fwd=\"0\"") && html.contains("data-fwd=\"1\""),
        "{html}"
    );
    assert!(html.contains("a.pdf") && html.contains("2 KB"));
    let (_, html) = call(
        &c.app,
        Request::get("/compose?thread=5")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(
        html.contains("data-fwd=\"0\""),
        "chips render for every mode; the island shows them for forward"
    );
    assert!(!html.contains("not included"), "{html}");
}

#[test]
fn mime_with_a_binary_attachment_round_trips() {
    let data: Vec<u8> = (0..=255u8).cycle().take(10_000).collect();
    let e = OutgoingEmail {
        from: "me@a.com".into(),
        to: vec!["a@x.com".into()],
        subject: "s".into(),
        text: "t".into(),
        html: Some("<p>t</p>".into()),
        message_id: "<x@a.com>".into(),
        attachments: vec![Attachment {
            filename: "bin.dat".into(),
            content_type: "application/octet-stream".into(),
            data: data.clone(),
        }],
        ..Default::default()
    };
    let raw = build_mime(&e);
    assert!(String::from_utf8_lossy(&raw).contains("multipart/mixed"));
    let got = parse::attachments(&raw);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0.filename, "bin.dat");
    assert_eq!(got[0].1, data);
}
