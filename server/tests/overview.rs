//! Overview grid (`GET /overview`) and rich empty states (`GET /empty/facts`).

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, SyncState, set_sync_state, upsert_message};
use email_server::db::{Container, Db, thread_state};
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
    // Keep the receiver alive: handlers may queue Gmail commands.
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

fn add(state: &AppState, id: i64, c: Container) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: format!("s{id}@x.com"),
                subject: format!("zebra subject {id}"),
                body_text: "hello zebra".into(),
                received_at: 1_700_000_000 + id,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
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

#[tokio::test]
async fn overview_shows_four_quadrants() {
    let (app, state) = ctx();
    add(&state, 1, Container::NeedsAnswer);
    add(&state, 2, Container::NeedsAnswer);
    add(&state, 3, Container::Feed);
    add(&state, 4, Container::Screener);
    add(&state, 5, Container::Done);
    let (st, h) = get(&app, "/overview").await;
    assert_eq!(st, StatusCode::OK);
    for c in ["needs-answer", "waiting", "feed", "paper-trail"] {
        assert!(h.contains(&format!(r#"data-quad="{c}""#)), "{c}: {h}");
        assert!(
            h.contains(&format!(r##"hx-get="/containers/{c}" hx-target="#list""##)),
            "open link {c}"
        );
    }
    // Feed and Records share one tabbed card: Records is the hidden tab until picked.
    assert_eq!(h.matches("<section class=\"quad").count(), 5);
    assert!(
        h.contains(r#"<section class="quad" data-quad="paper-trail" data-tab="fr" hidden"#),
        "{h}"
    );
    // Rows land in their own quadrant, with the usual row markup (actions work on them).
    let feed = h.split(r#"data-quad="feed""#).nth(1).unwrap();
    let feed = feed.split("</section>").next().unwrap();
    assert!(feed.contains("zebra subject 3") && !feed.contains("zebra subject 1"));
    assert!(feed.contains(r#"data-thrid="3""#) && feed.contains(r#"data-container="feed""#));
    assert!(h.contains(r#"<span class="list-n">2</span>"#), "{h}");
    // Done and Screener are not quadrants; the Screener backlog is linked.
    assert!(!h.contains("zebra subject 5") && !h.contains("zebra subject 4"));
    assert!(h.contains("<strong>1</strong> new in Screener"), "{h}");
    // Empty quadrants get a compact empty state; the wide-screen default is a toggle.
    let waiting = h.split(r#"data-quad="waiting""#).nth(1).unwrap();
    let waiting = waiting.split("</section>").next().unwrap();
    assert!(waiting.contains("quad-empty") && waiting.contains("Nothing pending"));
    assert!(!feed.contains("quad-empty"));
    assert!(h.contains("data-overview-default"));
}

#[tokio::test]
async fn overview_is_in_the_sidebar() {
    let (app, _) = ctx();
    let (_, h) = get(&app, "/sidebar").await;
    assert!(h.contains(r##"href="#overview""##) && h.contains(r#"hx-get="/overview""#));
}

#[tokio::test]
async fn empty_container_has_context_and_actions() {
    let (app, _) = ctx();
    let (st, h) = get(&app, "/containers/needs-answer").await;
    assert_eq!(st, StatusCode::OK);
    assert!(h.contains("You're all caught up"));
    assert!(
        h.contains(r#"hx-get="/empty/facts?view=needs-answer""#),
        "{h}"
    );
    assert!(
        h.contains(r##"hx-get="/compose" hx-target="#pane""##),
        "{h}"
    );
    assert!(h.contains(r#"hx-get="/containers/feed""#) && h.contains("<kbd>g f</kbd>"));
    // A filtered list that matches nothing offers to clear the filters instead.
    let (_, h) = get(&app, "/containers/feed?f=unread").await;
    assert!(h.contains("Nothing matches these filters"));
    assert!(h.contains(r#"hx-get="/containers/feed""#) && h.contains("<kbd>f x</kbd>"));
    assert!(!h.contains("/empty/facts"));
    // Every list view has the rich empty state.
    for (uri, view) in [
        ("/containers/screener", "screener"),
        ("/containers/done", "done"),
        ("/view/needs-action", "needs-you"),
        ("/view/label?label=Work", "label"),
        ("/view/snoozed", "snoozed"),
    ] {
        let (_, h) = get(&app, uri).await;
        assert!(h.contains(&format!("/empty/facts?view={view}")), "{uri}");
        assert!(h.contains("empty-art"), "{uri}");
    }
}

#[tokio::test]
async fn empty_facts_point_elsewhere() {
    let (app, state) = ctx();
    let (_, h) = get(&app, "/empty/facts?view=needs-answer").await;
    assert!(h.contains("Inbox zero"), "{h}");
    assert!(!h.contains("Synced") && !h.contains("snooze"));

    add(&state, 1, Container::Feed);
    add(&state, 2, Container::Feed);
    add(&state, 3, Container::Screener);
    add(&state, 4, Container::NeedsAnswer);
    let wake = email_server::db::now_unix() + 7200;
    state
        .db
        .with_conn(move |c| {
            let st = SyncState {
                uid_validity: 1,
                last_uid: 4,
                highest_modseq: 1,
            };
            set_sync_state(c, "[Gmail]/All Mail", st)?;
            thread_state::snooze(c, 4, wake)?;
            Ok(())
        })
        .unwrap();
    let (st, h) = get(&app, "/empty/facts?view=waiting").await;
    assert_eq!(st, StatusCode::OK);
    assert!(h.contains("<strong>2</strong> in Feed"), "{h}");
    assert!(h.contains("<strong>1</strong> in Screener"), "{h}");
    assert!(h.contains(r#"hx-get="/containers/feed""#));
    assert!(!h.contains("Inbox zero"));
    assert!(h.contains("Synced") && h.contains("data-ts="));
    assert!(h.contains(&format!(r#"data-ts="{wake}""#)), "{h}");
    assert!(h.contains(r#"hx-get="/view/snoozed""#));
    // The view's own count is not repeated.
    let (_, h) = get(&app, "/empty/facts?view=feed").await;
    assert!(!h.contains("in Feed") && h.contains("in Screener"));
}

#[tokio::test]
async fn overview_quad_stacks_like_the_container_view() {
    let (app, state) = ctx();
    for n in 1..=3 {
        add(&state, n, Container::NeedsAnswer);
        state
            .db
            .with_conn(|c| {
                email_server::db::workflow::set_group(
                    c,
                    n,
                    Some(&email_server::workflow::Group {
                        kind: "github".into(),
                        key: "github:o/r".into(),
                        title: "o/r".into(),
                    }),
                )
            })
            .unwrap();
    }
    add(&state, 9, Container::NeedsAnswer);
    let (_, h) = get(&app, "/overview").await;
    let q = h.split(r#"data-quad="needs-answer""#).nth(1).unwrap();
    let q = q.split("</section>").next().unwrap();
    assert!(q.contains(r#"<li class="stack" id="s-github:o/r""#), "{q}");
    assert_eq!(q.matches("thread-row stack-head").count(), 1);
    assert!(q.contains(r#"<span class="stack-n" title="Conversations in stack">3</span>"#));
    assert!(q.contains("zebra subject 9"));
    // Same markup as the container view.
    let (_, c) = get(&app, "/containers/needs-answer").await;
    assert!(c.contains(r#"<li class="stack" id="s-github:o/r""#));
}

#[tokio::test]
async fn overview_quad_shows_12_items() {
    let (app, state) = ctx();
    for n in 1..=30 {
        add(&state, n, Container::Feed);
    }
    let (_, h) = get(&app, "/overview").await;
    let q = h.split(r#"data-quad="feed""#).nth(1).unwrap();
    let q = q.split("</section>").next().unwrap();
    assert_eq!(q.matches("<li ").count(), 12, "{q}");
    // Newest first; "All N" still counts every thread.
    assert!(q.contains("zebra subject 30") && !q.contains("zebra subject 18<"));
    assert!(q.contains("All 30 in"), "total stays");
}

#[tokio::test]
async fn overview_draws_five_items_first_and_the_rest_later() {
    let (app, state) = ctx();
    for n in 1..=30 {
        add(&state, n, Container::Feed);
    }
    let (_, h) = get(&app, "/overview").await;
    let q = h.split(r#"data-quad="feed""#).nth(1).unwrap();
    let q = q.split("</section>").next().unwrap();
    let (now, later) = q.split_once("<template data-later>").expect("later rows");
    assert_eq!(now.matches("<li ").count(), 5, "{now}");
    let later = later.split("</template>").next().unwrap();
    assert_eq!(later.matches("<li ").count(), 7, "{later}");
    // Newest first across both parts.
    assert!(
        now.contains("zebra subject 30")
            && later.contains("zebra subject 19<")
            && now.contains("zebra subject 26<")
    );
    // A short card has no template.
    let w = h
        .split(r#"data-quad="waiting""#)
        .nth(1)
        .unwrap()
        .split("</section>")
        .next()
        .unwrap();
    assert!(!w.contains("<template"), "{w}");
}

#[tokio::test]
async fn overview_has_a_todo_quad_and_feed_records_tabs() {
    let (app, state) = ctx();
    add(&state, 3, Container::Feed);
    add(&state, 4, Container::PaperTrail);
    add(&state, 7, Container::NeedsAnswer);
    state
        .db
        .with_conn(|c| thread_state::set_todo(c, 7, true, None).map(|_| ()))
        .unwrap();
    let (_, h) = get(&app, "/overview").await;
    // Reading order: Needs answer, Waiting, Feed | Records (one card), To do.
    let pos = |k: &str| {
        h.find(&format!(r#"data-quad="{k}""#))
            .unwrap_or_else(|| panic!("{k}: {h}"))
    };
    assert!(pos("needs-answer") < pos("waiting") && pos("waiting") < pos("feed"));
    assert!(pos("feed") < pos("paper-trail") && pos("paper-trail") < pos("todo"));
    // To do rows act like the To do view (Done completes, Waiting / Move leave).
    let todo = h.split(r#"data-quad="todo""#).nth(1).unwrap();
    let todo = todo.split("</section>").next().unwrap();
    assert!(
        todo.contains("zebra subject 7") && todo.contains(r#"data-container="todo""#),
        "{todo}"
    );
    assert!(todo.contains(r#"hx-get="/view/todos""#));
    // Both tabs render their rows; each card head has the same tab control.
    let feed = h
        .split(r#"data-quad="feed""#)
        .nth(1)
        .unwrap()
        .split("</section>")
        .next()
        .unwrap();
    let rec = h
        .split(r#"data-quad="paper-trail""#)
        .nth(1)
        .unwrap()
        .split("</section>")
        .next()
        .unwrap();
    assert!(feed.contains("zebra subject 3") && rec.contains("zebra subject 4"));
    for q in [feed, rec] {
        assert!(
            q.contains(r#"role="tablist""#)
                && q.contains(r#"data-quad-tab="feed""#)
                && q.contains(r#"data-quad-tab="paper-trail""#)
        );
    }
    assert!(feed.contains(r#"data-quad-tab="feed" aria-selected="true""#));
    assert!(rec.contains(r#"data-quad-tab="paper-trail" aria-selected="true""#));
}

/// The `a` of the Sweep entry in the sidebar, or the Overview's Sweep button.
fn sweep_link(h: &str) -> &str {
    let at = h
        .find(r#"hx-get="/sweep""#)
        .unwrap_or_else(|| panic!("{h}"));
    let rest = &h[at..];
    &rest[..rest
        .find("</a>")
        .or_else(|| rest.find("</button>"))
        .unwrap()]
}

#[tokio::test]
async fn sweep_count_shows_open_batches_in_sidebar_and_overview() {
    let (app, state) = ctx();
    let (_, h) = get(&app, "/sidebar").await;
    assert!(!sweep_link(&h).contains("count"), "{h}");
    let (_, h) = get(&app, "/overview").await;
    assert!(!sweep_link(&h).contains("count"), "{h}");
    // Old unread automated Feed mail: one `rest` batch.
    for id in [3, 4] {
        state
            .db
            .with_conn(|conn| {
                let m = NewMessage {
                    gm_msgid: id,
                    gm_thrid: id,
                    imap_uid: id as u32,
                    message_id_header: format!("<m{id}@x>"),
                    from_addr: format!("noreply@shop{id}.example"),
                    subject: format!("Your order {id}"),
                    received_at: 1_700_000_000 + id,
                    ..Default::default()
                };
                upsert_message(conn, &m, Container::Feed)?;
                Ok(())
            })
            .unwrap();
    }
    let (_, h) = get(&app, "/sidebar").await;
    let s = sweep_link(&h);
    assert!(s.contains(r#"class="count""#) && s.contains(">1<"), "{s}");
    let (_, h) = get(&app, "/overview").await;
    let s = sweep_link(&h);
    assert!(s.contains(r#"class="count""#) && s.contains(">1<"), "{s}");
    // Gone from the candidates (Done): the cached count follows.
    state
        .db
        .with_conn(|c| {
            c.execute("UPDATE threads SET container = 'done'", [])?;
            Ok(())
        })
        .unwrap();
    let (_, h) = get(&app, "/sidebar").await;
    assert!(!sweep_link(&h).contains("count"), "{h}");
}
