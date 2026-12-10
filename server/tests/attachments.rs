//! Attachment download: `GET /messages/{gm_msgid}/attachments/{n}` (v17 WP-1).

mod common;
use common::router;
use std::collections::HashMap;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::Db;
use email_server::imap::{FETCH_TOO_LARGE, IMAP_OFFLINE, ImapCommand};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use mail_builder::MessageBuilder;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";

fn raw_mail() -> Vec<u8> {
    MessageBuilder::new()
        .from("a@x.example")
        .to("me@gmail.com")
        .subject("files")
        .text_body("see attached")
        .attachment("image/png", "pic.png", b"\x89PNG\r\n\x1a\nfake".to_vec())
        .attachment(
            "text/html",
            "page.html",
            b"<script>alert(1)</script>".to_vec(),
        )
        .attachment(
            "image/svg+xml",
            "logo.svg",
            b"<svg onload=alert(1)/>".to_vec(),
        )
        .attachment(
            "application/pdf",
            "Rechnung \"Ü\"\r\n.pdf",
            b"%PDF-1.4\n".to_vec(),
        )
        .write_to_vec()
        .unwrap()
}

/// App plus a fake IMAP worker answering `FetchRaw` with `answer(gm_msgid)`.
fn app(answer: impl Fn(i64) -> Result<Vec<u8>, String> + Send + 'static) -> Router {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(8);
    let (imap_tx, mut rx) = mpsc::channel(16);
    tokio::spawn(async move {
        while let Some(cmd) = rx.recv().await {
            if let ImapCommand::FetchRaw { gm_msgid, ack } = cmd {
                let _ = ack.send(answer(gm_msgid));
            }
        }
    });
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    router(state)
}

async fn get(app: &Router, uri: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
    let req = Request::builder()
        .uri(uri)
        .header(header::COOKIE, common::cookie())
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let (st, h) = (res.status(), res.headers().clone());
    (
        st,
        h,
        res.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
}

fn hdr<'a>(h: &'a HeaderMap, k: &str) -> &'a str {
    h.get(k).and_then(|v| v.to_str().ok()).unwrap_or("")
}

fn mail_app() -> Router {
    let map: HashMap<i64, Vec<u8>> = HashMap::from([(1, raw_mail())]);
    app(move |id| map.get(&id).cloned().ok_or_else(|| "not found".into()))
}

#[tokio::test]
async fn download_sets_safe_headers() {
    let (st, h, body) = get(&mail_app(), "/messages/1/attachments/0").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(hdr(&h, "content-type"), "image/png");
    assert!(body.starts_with(b"\x89PNG"));
    assert_eq!(
        hdr(&h, "content-disposition"),
        "attachment; filename=\"pic.png\"; filename*=UTF-8''pic.png"
    );
    assert_eq!(hdr(&h, "x-content-type-options"), "nosniff");
    assert_eq!(hdr(&h, "cache-control"), "private, no-store");
    assert_eq!(
        hdr(&h, "content-security-policy"),
        "sandbox; default-src 'none'"
    );
}

#[tokio::test]
async fn html_and_svg_are_octet_stream_and_never_inline() {
    for n in [1, 2] {
        let (st, h, _) = get(
            &mail_app(),
            &format!("/messages/1/attachments/{n}?inline=1"),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(hdr(&h, "content-type"), "application/octet-stream");
        assert!(hdr(&h, "content-disposition").starts_with("attachment;"));
    }
}

#[tokio::test]
async fn inline_only_for_raster_images_and_pdf() {
    let a = mail_app();
    let (_, h, _) = get(&a, "/messages/1/attachments/0?inline=1").await;
    assert!(hdr(&h, "content-disposition").starts_with("inline;"));
    let (_, h, _) = get(&a, "/messages/1/attachments/3?inline=1").await;
    assert_eq!(hdr(&h, "content-type"), "application/pdf");
    assert!(hdr(&h, "content-disposition").starts_with("inline;"));
    let (_, h, _) = get(&a, "/messages/1/attachments/3").await;
    assert!(hdr(&h, "content-disposition").starts_with("attachment;"));
}

#[tokio::test]
async fn hostile_filename_cannot_split_the_header() {
    let (_, h, _) = get(&mail_app(), "/messages/1/attachments/3").await;
    let d = hdr(&h, "content-disposition");
    assert!(d.contains("filename=\"Rechnung _"), "{d}");
    assert!(!d.contains('\n') && !d.contains('\r'));
    assert_eq!(d.matches('"').count(), 2, "{d}");
}

#[tokio::test]
async fn unknown_index_or_message_is_404() {
    let a = mail_app();
    assert_eq!(
        get(&a, "/messages/1/attachments/9").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&a, "/messages/2/attachments/0").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn imap_offline_is_503_with_a_clear_message() {
    let a = app(|_| Err(IMAP_OFFLINE.into()));
    let (st, _, body) = get(&a, "/messages/1/attachments/0").await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    assert!(String::from_utf8_lossy(&body).contains("not reachable"));
}

#[tokio::test]
async fn too_large_is_413() {
    let a = app(|_| Err(FETCH_TOO_LARGE.into()));
    let (st, _, body) = get(&a, "/messages/1/attachments/0").await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
    assert!(String::from_utf8_lossy(&body).contains("too large"));
}

#[tokio::test]
async fn needs_a_session() {
    let req = Request::builder()
        .uri("/messages/1/attachments/0")
        .body(Body::empty())
        .unwrap();
    let res = mail_app().oneshot(req).await.unwrap();
    assert_ne!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn thread_view_lists_attachments_with_links() {
    use email_server::db::threads::{NewMessage, upsert_message};
    use email_server::db::{Container, attachments};
    use email_server::imap::parse::AttachmentMeta;
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(8);
    let (imap_tx, _rx) = mpsc::channel(16);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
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
                body_text: "hi".into(),
                has_attachments: true,
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000,
                ..Default::default()
            };
            upsert_message(c, &m, Container::NeedsAnswer)?;
            let a = |n: &str, t: &str, size| AttachmentMeta {
                filename: n.into(),
                content_type: t.into(),
                size,
                ..Default::default()
            };
            attachments::set(
                c,
                5,
                &[
                    a("pic.png", "image/png", 2048),
                    a("page.html", "text/html", 9),
                ],
            )?;
            Ok(())
        })
        .unwrap();
    let req = Request::builder()
        .uri("/threads/5")
        .header(header::COOKIE, common::cookie())
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    let res = router(state).oneshot(req).await.unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    let html = String::from_utf8_lossy(&body);
    assert_eq!(st, StatusCode::OK);
    assert!(html.contains("href=\"/messages/5/attachments/1\""));
    assert!(html.contains("2 KB"));
    assert_eq!(
        html.matches("?inline=1").count(),
        1,
        "only the PNG previews"
    );
}

fn cid_mail_app() -> Router {
    let raw = MessageBuilder::new()
        .from("a@x.example")
        .to("me@gmail.com")
        .subject("inline")
        .html_body("<img src=\"cid:pic\"><img src=\"cid:vec\">")
        .inline("image/png", "pic", b"\x89PNG\r\n\x1a\nfake".to_vec())
        .inline("image/svg+xml", "vec", b"<svg onload=alert(1)/>".to_vec())
        .write_to_vec()
        .unwrap();
    let map: HashMap<i64, Vec<u8>> = HashMap::from([(1, raw)]);
    app(move |id| map.get(&id).cloned().ok_or_else(|| "not found".into()))
}

#[tokio::test]
async fn cid_route_serves_inline_png_and_refuses_svg_and_unknown() {
    let a = cid_mail_app();
    let (st, h, body) = get(&a, "/messages/1/cid/pic").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(hdr(&h, "content-type"), "image/png");
    assert!(body.starts_with(b"\x89PNG"));
    assert_eq!(hdr(&h, "x-content-type-options"), "nosniff");
    assert_eq!(hdr(&h, "cache-control"), "private, max-age=86400");
    assert_eq!(
        hdr(&h, "content-security-policy"),
        "sandbox; default-src 'none'"
    );
    assert_eq!(
        get(&a, "/messages/1/cid/vec").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&a, "/messages/1/cid/nope").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&a, "/messages/9/cid/pic").await.0,
        StatusCode::NOT_FOUND
    );
}
