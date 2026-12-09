//! Sender categories: `GET /categories`, `POST /categories/set`, row chips, `category:` search.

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

const CFG: &str = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";

fn ctx() -> (Router, AppState) {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, rx) = mpsc::channel(1024);
    std::mem::forget(rx);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    (router(state.clone()), state)
}

fn add(state: &AppState, n: i64, from: &str, c: Container) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: n,
                gm_thrid: n,
                imap_uid: n as u32,
                message_id_header: format!("<m{n}@x>"),
                from_addr: from.into(),
                from_name: "Sender".into(),
                subject: format!("subject {n}"),
                body_text: "hello".into(),
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000 + n,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    body: &str,
    hx_target: Option<&str>,
) -> (StatusCode, Option<String>, String) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::COOKIE, common::cookie());
    if let Some(t) = hx_target {
        req = req.header("hx-target", t);
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let st = res.status();
    let trig = res
        .headers()
        .get("hx-trigger")
        .map(|v| v.to_str().unwrap().to_string());
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, trig, String::from_utf8_lossy(&b).into_owned())
}

#[tokio::test]
async fn view_lists_senders_with_the_markup_contract() {
    let (app, st) = ctx();
    add(&st, 1, "noreply@github.com", Container::Feed);
    add(&st, 2, "ann@corp.example", Container::NeedsAnswer);
    add(&st, 3, "me@gmail.com", Container::Done);
    let (code, _, h) = call(&app, "GET", "/categories", "", None).await;
    assert_eq!(code, StatusCode::OK);
    for needle in [
        r#"id="categories""#,
        r#"data-view="categories""#,
        r#"data-cat-filter="none""#,
        r#"data-cat-filter="finance""#,
        r#"id="cat-form""#,
        r#"data-addr="noreply@github.com""#,
        r#"data-suggest="dev""#,
        r#"data-source="auto""#,
        r#"data-set="finance""#,
        "data-set-domain",
        r##"href="#search?q=from:ann@corp.example""##,
    ] {
        assert!(h.contains(needle), "missing {needle} in {h}");
    }
    assert!(
        !h.contains("data-addr=\"me@gmail.com\""),
        "own address listed"
    );
    // Body only for the search box.
    let (_, _, b) = call(&app, "GET", "/categories?q=ann", "", Some("cat-body")).await;
    assert!(b.contains("ann@corp.example") && !b.contains("github.com\""));
    assert!(!b.contains("cat-head"));
    assert_eq!(
        call(&app, "GET", "/categories?cat=zzz", "", None).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn set_and_clear_and_validation() {
    let (app, st) = ctx();
    add(&st, 1, "ann@corp.example", Container::NeedsAnswer);
    add(&st, 2, "bob@corp.example", Container::NeedsAnswer);
    let (code, trig, h) = call(
        &app,
        "POST",
        "/categories/set",
        "pattern=%40Corp.example&category=finance&cat=none&q=",
        None,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{h}");
    assert_eq!(trig.as_deref(), Some("mail-changed"));
    assert!(h.contains(r#"hx-swap-oob="true""#), "{h}");
    // `none` filter: both rows are now categorized, so the list is empty.
    assert!(!h.contains("data-addr="), "{h}");
    let (_, _, h) = call(&app, "GET", "/categories?cat=finance", "", None).await;
    assert!(h.contains(r#"data-addr="ann@corp.example""#) && h.contains(r#"data-source="manual""#));
    let (code, _, _) = call(
        &app,
        "POST",
        "/categories/set",
        "pattern=ann%40corp.example&category=clear",
        None,
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    for body in [
        "category=finance",
        "pattern=a%40b.example&category=nope",
        "pattern=%40gmail.com&category=finance",
    ] {
        let (code, _, _) = call(&app, "POST", "/categories/set", body, None).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{body}");
    }
}

#[tokio::test]
async fn thread_rows_carry_the_chip_and_search_filters() {
    let (app, st) = ctx();
    add(&st, 1, "noreply@github.com", Container::Feed);
    add(&st, 2, "ann@corp.example", Container::Feed);
    let (_, _, h) = call(&app, "GET", "/containers/feed", "", None).await;
    assert!(h.contains("chip-cat"), "{h}");
    assert!(
        h.contains(r#"data-cat="dev""#) && h.contains("Work &amp; Dev · auto"),
        "{h}"
    );
    assert_eq!(
        h.matches("chip-cat").count(),
        1,
        "uncategorized rows get no chip"
    );
    call(
        &app,
        "POST",
        "/categories/set",
        "pattern=ann%40corp.example&category=other",
        None,
    )
    .await;
    let (_, _, h) = call(&app, "GET", "/containers/feed", "", None).await;
    assert!(h.contains("Other · set by you"), "{h}");
    let (_, _, h) = call(&app, "GET", "/search?q=category%3Adev", "", None).await;
    assert!(h.contains("subject 1") && !h.contains("subject 2"), "{h}");
}

#[tokio::test]
async fn view_pages_30_senders_with_a_tail() {
    let (app, st) = ctx();
    for n in 1..=50 {
        add(&st, n, &format!("p{n:03}@corp{n}.example"), Container::Feed);
    }
    let (_, _, h) = call(&app, "GET", "/categories", "", None).await;
    assert_eq!(h.matches("class=\"cat-row").count(), 30);
    assert!(h.contains("class=\"cat-more\""), "tail");
    assert!(h.contains(r#"hx-get="/categories?offset=30""#), "{h}");
    // The tail answer: the next rows and no further tail, without the page chrome.
    let (code, _, p) = call(&app, "GET", "/categories?offset=30", "", Some("this")).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(p.matches("class=\"cat-row").count(), 20);
    assert!(!p.contains("cat-more") && !p.contains("cat-head") && !p.contains("cat-form"));
    // Filters ride along in the tail URL.
    let (_, _, b) = call(
        &app,
        "GET",
        "/categories?q=corp&cat=none",
        "",
        Some("cat-body"),
    )
    .await;
    assert!(
        b.contains(r#"hx-get="/categories?cat=none&amp;q=corp&amp;offset=30""#),
        "{b}"
    );
}

#[tokio::test]
async fn rows_carry_no_inline_svg_in_the_button_group() {
    let (app, st) = ctx();
    for n in 1..=100 {
        add(&st, n, &format!("p{n:03}@corp{n}.example"), Container::Feed);
    }
    let (_, _, h) = call(&app, "GET", "/categories", "", None).await;
    let rows = h.matches("class=\"cat-row").count();
    assert_eq!(rows, 30);
    let mut rest = h.as_str();
    while let Some(i) = rest.find("class=\"cat-set\"") {
        rest = &rest[i..];
        let end = rest.find("</span>").unwrap();
        assert!(!rest[..end].contains("<svg"), "svg in cat-set");
        rest = &rest[end..];
    }
    let list = &h[h.find("<ul class=\"cat-list\"").unwrap()..];
    let list = &list[..list.find("</ul>").unwrap()];
    assert!(
        list.len() / rows < 2000,
        "{} bytes per row",
        list.len() / rows
    );
}

/// fix3: the ten category buttons live once in `template#cat-set-tpl`; rows carry an empty
/// `span.cat-set` (filled on the cursor / hovered row by `categories.ts`).
#[tokio::test]
async fn category_buttons_come_from_one_template() {
    let (app, st) = ctx();
    for n in 1..=20 {
        add(&st, n, &format!("p{n:03}@corp{n}.example"), Container::Feed);
    }
    let (_, _, h) = call(&app, "GET", "/categories", "", None).await;
    assert_eq!(h.matches("<template id=\"cat-set-tpl\">").count(), 1, "{h}");
    assert_eq!(h.matches("class=\"cat-btn\"").count(), 10, "{h}");
    let list = &h[h.find("<ul class=\"cat-list\"").unwrap()..];
    let list = &list[..list.find("</ul>").unwrap()];
    assert!(!list.contains("cat-btn"), "buttons in rows");
    assert_eq!(list.matches("class=\"cat-set\"").count(), 20);
    let list = list.len() / 20;
    assert!(list < 1000, "{list} bytes per row");
}
