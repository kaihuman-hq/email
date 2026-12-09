//! v21 WP-C (D3): search order (`best`), spelling variants, `OR`, the fallback ladder and
//! highlight markers, on a fixed corpus of 30 mails (db level).

use email_server::db::Db;
use email_server::db::search::{search, search_ladder};
use email_server::db::search_query::{self, Sort, parse};
use email_server::db::threads::{Container, NewMessage, upsert_message};
use rusqlite::Connection;

const DAY: i64 = 86_400;
const NOW: i64 = 1_000 * DAY;
const ME: &str = "me@home.example";

struct Mail {
    thr: i64,
    days: i64,
    name: &'static str,
    addr: &'static str,
    subject: &'static str,
    body: &'static str,
}

fn put(c: &mut Connection, id: i64, m: &Mail) {
    let msg = NewMessage {
        gm_msgid: id,
        gm_thrid: m.thr,
        imap_uid: id as u32,
        message_id_header: format!("<{id}@q>"),
        from_addr: m.addr.into(),
        from_name: m.name.into(),
        to_addrs: vec![ME.into()],
        subject: m.subject.into(),
        body_text: m.body.into(),
        received_at: NOW - m.days * DAY,
        ..Default::default()
    };
    upsert_message(c, &msg, Container::Feed).unwrap();
}

#[rustfmt::skip]
const SPECIAL: &[Mail] = &[
    // 1 / 2: the same word in the subject vs only in the body, same age.
    Mail { thr: 1, days: 5, name: "Pat", addr: "pat@a.example", subject: "Kestrel launch plan", body: "hello there" },
    Mail { thr: 2, days: 5, name: "Quinn", addr: "quinn@b.example", subject: "Weekly notes", body: "hello there we mentioned the kestrel today" },
    // 3 / 4: sender name vs body, same age.
    Mail { thr: 3, days: 6, name: "Zephyr Jones", addr: "zj@c.example", subject: "Lunch", body: "hello there friend" },
    Mail { thr: 4, days: 6, name: "Rob", addr: "rob@d.example", subject: "Lunch", body: "hello there zephyr friend" },
    // 5 / 6: identical text, different age.
    Mail { thr: 5, days: 2, name: "Sam", addr: "sam@e.example", subject: "Osprey tickets", body: "osprey osprey" },
    Mail { thr: 6, days: 200, name: "Sam", addr: "sam@e.example", subject: "Osprey tickets", body: "osprey osprey" },
    // 7 / 8: old subject hit vs recent body hit (best vs newest).
    Mail { thr: 7, days: 60, name: "Tia", addr: "tia@f.example", subject: "Heron migration", body: "plain text" },
    Mail { thr: 8, days: 1, name: "Uma", addr: "uma@g.example", subject: "Weekly notes", body: "plain text about the heron" },
    // 9 / 10: German spellings.
    Mail { thr: 9, days: 8, name: "Vic", addr: "vic@h.example", subject: "Termin mit Müller", body: "bitte kommen" },
    Mail { thr: 10, days: 9, name: "Wen", addr: "wen@i.example", subject: "Adresse", body: "Hauptstraße 5 und Mueller" },
    Mail { thr: 11, days: 9, name: "Xia", addr: "xia@j.example", subject: "Adresse neu", body: "Bahnhofstrasse 7" },
    // 12: two messages in one thread, words in different messages (ladder step 2).
    Mail { thr: 12, days: 12, name: "Yan", addr: "yan@k.example", subject: "Plan", body: "the launch is on friday" },
    Mail { thr: 12, days: 11, name: "Me", addr: ME, subject: "Re: Plan", body: "the review is on monday" },
    // 13: prefixes (step 3).
    Mail { thr: 13, days: 13, name: "Zed", addr: "zed@l.example", subject: "Invoice Rechnung 2024", body: "see attached" },
    // 14: step 4 (one of two words).
    Mail { thr: 14, days: 14, name: "Ann", addr: "ann@corp.example", subject: "Quarterly invoice", body: "please pay" },
    Mail { thr: 15, days: 3, name: "Bob", addr: "bob@corp.example", subject: "Gadget", body: "a gizmo thing" },
    // 16: markup in a body stays raw in the excerpt.
    Mail { thr: 16, days: 4, name: "Eve", addr: "eve@m.example", subject: "Notes", body: "<script>alert(1)</script> and the marmot appeared" },
];

fn filler(c: &mut Connection) {
    let words = [
        "status", "report", "budget", "meeting", "notes", "agenda", "update", "review",
    ];
    for i in 0..14i64 {
        let thr = 100 + i;
        let body = format!(
            "{} {} {} item {i}",
            words[(i % 8) as usize],
            words[((i + 3) % 8) as usize],
            words[((i + 5) % 8) as usize]
        );
        let subject = format!("Weekly update {i}");
        put(
            c,
            1000 + i,
            &Mail {
                thr,
                days: 20 + i,
                name: "List",
                addr: "list@l.example",
                subject: Box::leak(subject.into_boxed_str()),
                body: Box::leak(body.into_boxed_str()),
            },
        );
    }
}

fn corpus(c: &mut Connection) {
    for (i, m) in SPECIAL.iter().enumerate() {
        put(c, i as i64 + 1, m);
    }
    filler(c);
}

fn ids_of(c: &Connection, q: &str) -> Vec<i64> {
    search(c, &parse(q), &[ME.into()], NOW, 50)
        .unwrap()
        .into_iter()
        .map(|h| h.thread.gm_thrid)
        .collect()
}

fn with_corpus(f: impl FnOnce(&Connection)) {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        corpus(c);
        f(c);
        Ok(())
    })
    .unwrap();
}

fn pos(v: &[i64], id: i64) -> usize {
    v.iter()
        .position(|x| *x == id)
        .unwrap_or_else(|| panic!("{id} not in {v:?}"))
}

#[test]
fn best_ranks_subject_above_body() {
    with_corpus(|c| {
        let r = ids_of(c, "kestrel");
        assert_eq!(r, vec![1, 2], "subject hit first");
    });
}

#[test]
fn best_ranks_sender_name_above_body() {
    with_corpus(|c| {
        let r = ids_of(c, "zephyr");
        assert_eq!(r, vec![3, 4]);
    });
}

#[test]
fn best_prefers_newer_of_two_equal_hits() {
    with_corpus(|c| assert_eq!(ids_of(c, "osprey"), vec![5, 6]));
}

#[test]
fn best_still_beats_a_recent_weak_hit_and_newest_flips_it() {
    with_corpus(|c| {
        assert_eq!(
            ids_of(c, "heron"),
            vec![7, 8],
            "best: old subject hit first"
        );
        assert_eq!(ids_of(c, "heron sort:newest"), vec![8, 7]);
        assert_eq!(ids_of(c, "heron sort:oldest"), vec![7, 8]);
        assert_eq!(ids_of(c, "heron sort:best"), vec![7, 8]);
        assert_eq!(parse("heron").sort, Sort::Best);
    });
}

#[test]
fn operator_only_queries_are_newest_first() {
    with_corpus(|c| {
        let r = ids_of(c, "from:list@l.example");
        let mut want = r.clone();
        want.sort_unstable();
        assert_eq!(r, want, "thread ids 100.. are older the higher they go");
        assert_eq!(r.len(), 14);
        assert_eq!(r.first(), Some(&100));
        let r = ids_of(c, "from:sam");
        assert_eq!(r, vec![5, 6]);
        assert_eq!(ids_of(c, "from:sam sort:oldest"), vec![6, 5]);
    });
}

#[test]
fn spelling_variants_find_each_other() {
    with_corpus(|c| {
        // Mueller <-> Müller
        let r = ids_of(c, "Mueller");
        assert!(r.contains(&9) && r.contains(&10), "{r:?}");
        let r = ids_of(c, "Müller");
        assert!(r.contains(&9) && r.contains(&10), "{r:?}");
        // Strasse <-> Straße (compounds: prefix match on the last word only)
        let r = ids_of(c, "Hauptstrasse");
        assert_eq!(r, vec![10]);
        let r = ids_of(c, "Hauptstraße");
        assert_eq!(r, vec![10]);
        let r = ids_of(c, "Bahnhofstraße");
        assert_eq!(r, vec![11]);
        let r = ids_of(c, "Bahnhofstrasse");
        assert_eq!(r, vec![11]);
    });
}

#[test]
fn or_finds_either_side() {
    with_corpus(|c| {
        let r = ids_of(c, "kestrel OR osprey");
        assert_eq!(r.len(), 4, "{r:?}");
        for id in [1, 2, 5, 6] {
            assert!(r.contains(&id), "{r:?}");
        }
        // AND with another word still applies.
        assert_eq!(ids_of(c, "tickets kestrel OR osprey"), vec![5, 6]);
        // Operators.
        let r = ids_of(c, "from:pat OR from:quinn");
        assert_eq!(r, vec![2, 1], "same age: newer thread id first");
        // Operator and word.
        let r = ids_of(c, "from:pat OR marmot");
        assert_eq!(r.len(), 2, "{r:?}");
        // Thread-level and message-level alternatives.
        let r = ids_of(c, "from:ann OR is:read");
        assert!(r.contains(&14), "{r:?}");
        let r = ids_of(c, "is:read OR from:ann");
        assert!(r.contains(&14), "{r:?}");
        // Lone OR is the word "or".
        assert!(ids_of(c, "OR").is_empty());
        // OR next to a scope is dropped.
        assert_eq!(ids_of(c, "kestrel OR in:feed"), vec![1, 2]);
        // Phase 2 works on groups: excerpt and hit.
        let h = search(c, &parse("marmot OR kestrel"), &[ME.into()], NOW, 50).unwrap();
        let eve = h.iter().find(|h| h.thread.gm_thrid == 16).unwrap();
        assert!(eve.excerpt.contains("\u{1}marmot\u{2}"), "{}", eve.excerpt);
    });
}

#[test]
fn ladder_steps() {
    with_corpus(|c| {
        let l = |q: &str| search_ladder(c, &parse(q), &[ME.into()], NOW, 50).unwrap();
        let exact = l("kestrel");
        assert_eq!(exact.step, 1);
        assert_eq!(exact.hits.len(), 2);

        // Words in two messages of one thread.
        let s2 = l("launch review");
        assert_eq!(s2.step, 2);
        assert_eq!(s2.hits.len(), 1);
        assert_eq!(s2.hits[0].thread.gm_thrid, 12);

        // Prefixes of both words in one message.
        let s3 = l("invo rech");
        assert_eq!(s3.step, 3);
        assert_eq!(s3.hits[0].thread.gm_thrid, 13);

        // Any word, ranked by how many matched.
        let s4 = l("invoice zzz");
        assert_eq!(s4.step, 4);
        let ids: Vec<i64> = s4.hits.iter().map(|h| h.thread.gm_thrid).collect();
        assert!(ids.contains(&13) && ids.contains(&14), "{ids:?}");
        let s4 = l("quarterly gizmo");
        assert_eq!(s4.step, 4);
        let ids: Vec<i64> = s4.hits.iter().map(|h| h.thread.gm_thrid).collect();
        assert_eq!(ids.len(), 2, "{ids:?}");
        let s4 = l("quarterly invoice zzz");
        assert_eq!(s4.step, 4);
        let ids: Vec<i64> = s4.hits.iter().map(|h| h.thread.gm_thrid).collect();
        assert!(pos(&ids, 14) < pos(&ids, 13), "two words beat one: {ids:?}");

        // Nothing at all; operator-only; OR groups do not use the ladder.
        let none = l("zzz qqq");
        assert!((none.hits.is_empty(), none.step) == (true, 1));
        assert_eq!(l("from:pat").step, 1);
        assert!(l("zzz OR qqq").hits.is_empty());
        assert!(l("").hits.is_empty());
        // `search` is step 1 only.
        assert!(ids_of(c, "launch review").is_empty());
    });
}

#[test]
fn excerpt_carries_markers_and_raw_markup() {
    with_corpus(|c| {
        let h = search(c, &parse("marmot"), &[ME.into()], NOW, 10).unwrap();
        assert_eq!(h.len(), 1);
        let e = &h[0].excerpt;
        assert!(e.contains("\u{1}marmot\u{2}"), "{e:?}");
        assert!(e.contains("<script>"), "markup stays raw: {e:?}");
        // Operator-only: no excerpt.
        let h = search(c, &parse("from:eve"), &[ME.into()], NOW, 10).unwrap();
        assert_eq!(h[0].excerpt, "");
    });
}

#[test]
fn highlight_words_include_variants() {
    let w = search_query::highlight_words(&parse("Mueller \"big deal\" OR x -no from:a"));
    assert!(w.contains(&"mueller".to_string()) && w.contains(&"muller".to_string()));
    assert!(w.contains(&"big".to_string()) && w.contains(&"x".to_string()));
    assert!(!w.contains(&"no".to_string()));
}

#[test]
fn no_input_panics_or_breaks_fts_syntax() {
    let long = "word ".repeat(2000);
    let weird = [
        "",
        " ",
        "\"",
        "\"\"",
        "\"unclosed phrase",
        "*",
        "**",
        "^",
        "^foo",
        "-",
        "--a",
        "-\"a b\"",
        ":",
        "a:",
        ":a",
        "(",
        ")",
        "()",
        "(a OR b",
        "a AND b",
        "a NOT b",
        "NOT",
        "NEAR(a b)",
        "NEAR",
        "OR",
        "OR OR",
        "a OR OR b",
        "a OR",
        "OR a",
        "a OR -b",
        "-a OR b",
        "\"a\" OR \"b c\"",
        "from:a OR",
        "sort:oldest OR",
        "in:feed OR in:trash OR x",
        "a OR b OR c OR d OR e",
        "mueller OR strasse OR straße OR müller",
        "ß ss ae oe ue ä ö ü",
        "日本語 の メール",
        "emoji 😀 OR 🎉",
        "col:umn col:",
        "a*b",
        "a-b c_d",
        "%_\\",
        "'; DROP TABLE messages; --",
        "{a b}",
        "a + b",
        "title: a OR from:",
        "zzz qqq OR",
        "a b c d e f g h i j",
    ];
    with_corpus(|c| {
        for q in weird.iter().copied().chain(std::iter::once(long.as_str())) {
            let p = parse(q);
            let _ = search_query::highlight_words(&p);
            search(c, &p, &[ME.into()], NOW, 20).unwrap_or_else(|e| panic!("search {q:?}: {e}"));
            search_ladder(c, &p, &[ME.into()], NOW, 20)
                .unwrap_or_else(|e| panic!("ladder {q:?}: {e}"));
            for sort in ["sort:newest", "sort:oldest"] {
                let p = parse(&format!("{q} {sort}"));
                search_ladder(c, &p, &[ME.into()], NOW, 20)
                    .unwrap_or_else(|e| panic!("ladder {q:?} {sort}: {e}"));
            }
        }
    });
}

mod common;
#[path = "imap_queue/fake.rs"]
mod fake;

// ---- web layer (v21 WP-C): highlight, ladder notice, recent, Gmail search ----

mod web_layer {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use email_server::config::Config;
    use email_server::imap::client::ImapClient;
    use email_server::imap::sync::{Timing, run_sync_with};
    use email_server::sender::SenderRegistry;
    use email_server::web::AppState;
    use http_body_util::BodyExt;
    use tokio::sync::{broadcast, mpsc};
    use tower::ServiceExt;

    use super::{common, fake};

    const CFG: &str = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\napp_password_env = \"PATH\"\n";

    fn state() -> (AppState, mpsc::Receiver<email_server::imap::ImapCommand>) {
        let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
        let (ui_tx, _) = broadcast::channel(16);
        let (imap_tx, rx) = mpsc::channel(16);
        let st = AppState {
            senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
            cfg,
            db: Db::open_in_memory().unwrap(),
            ui_tx,
            imap_tx,
        };
        (st, rx)
    }

    async fn send(app: &Router, req: Request<Body>) -> (StatusCode, String) {
        let res = app.clone().oneshot(req).await.unwrap();
        let st = res.status();
        let b = res.into_body().collect().await.unwrap().to_bytes();
        (st, String::from_utf8_lossy(&b).into_owned())
    }

    async fn get(app: &Router, uri: &str) -> (StatusCode, String) {
        let req = Request::get(uri)
            .header(header::COOKIE, common::cookie())
            .body(Body::empty())
            .unwrap();
        send(app, req).await
    }

    fn post_recent(q: &str, cookie: bool, site: Option<&str>) -> Request<Body> {
        let mut b = Request::post("/search/recent")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header("hx-request", "true");
        if cookie {
            b = b.header(header::COOKIE, common::cookie());
        }
        if let Some(s) = site {
            b = b.header("sec-fetch-site", s);
        }
        b.body(Body::from(format!("q={q}"))).unwrap()
    }

    fn corpus_app() -> Router {
        let (st, _rx) = state();
        st.db
            .with_conn(|c| {
                corpus(c);
                Ok(())
            })
            .unwrap();
        common::router(st)
    }

    #[tokio::test]
    async fn rows_highlight_and_stay_escaped() {
        let app = corpus_app();
        let (st, h) = get(&app, "/search?q=marmot").await;
        assert_eq!(st, StatusCode::OK);
        assert!(h.contains("<mark>marmot</mark>"), "{h}");
        assert!(h.contains("&lt;script&gt;alert(1)&lt;/script&gt;"), "{h}");
        assert!(!h.contains("<script>"), "{h}");
        assert!(!h.contains('\u{1}') && !h.contains('\u{2}'));
        assert!(!h.contains("search-notice"), "exact hit, no notice");
        // Subject and sender get marks too.
        let (_, h) = get(&app, "/search?q=kestrel").await;
        assert!(
            h.contains(r#"</span><mark>Kestrel</mark> launch plan"#),
            "{h}"
        );
        let (_, h) = get(&app, "/search?q=zephyr").await;
        assert!(h.contains(r#"<mark>Zephyr</mark> Jones"#), "{h}");
    }

    #[tokio::test]
    async fn looser_steps_show_the_notice_and_zero_results_keep_the_bar() {
        let app = corpus_app();
        let (_, h) = get(&app, "/search?q=quarterly%20gizmo").await;
        assert!(
            h.contains(r#"<p class="search-notice muted" data-step="4">"#),
            "{h}"
        );
        assert!(h.contains("No exact match. Showing looser matches."), "{h}");
        assert!(h.contains("any of the words"), "{h}");
        let (_, h) = get(&app, "/search?q=zzzqqq").await;
        assert!(!h.contains("search-notice"), "{h}");
        assert!(h.contains(r#"<nav class="filters sfilters""#), "{h}");
        assert!(
            h.contains(r#"data-f="gmail""#) && h.contains("gmail=1&amp;q=zzzqqq"),
            "{h}"
        );
    }

    #[tokio::test]
    async fn typo_step_names_the_corrected_word() {
        let app = corpus_app();
        let (_, h) = get(&app, "/search?q=invocie").await;
        assert!(h.contains(r#"data-step="5""#), "{h}");
        assert!(h.contains(r#"<s class="typed">invocie</s>"#), "{h}");
        assert!(h.contains(r#"data-fixed="invoice""#), "{h}");
        assert!(
            h.contains("<mark>Invoice</mark>"),
            "highlights the corrected word: {h}"
        );
        assert!(
            !h.contains("search-suggest"),
            "no Did you mean when rows show: {h}"
        );
    }

    #[tokio::test]
    async fn recent_searches_roundtrip_and_protection() {
        let (st, _rx) = state();
        let app = common::router(st);
        let (s, b) = get(&app, "/search/recent").await;
        assert_eq!((s, b.as_str()), (StatusCode::OK, ""));
        for q in ["one", "two", "one", "%20", "x%26y%3Cb%3E"] {
            let (s, _) = send(&app, post_recent(q, true, None)).await;
            assert_eq!(s, StatusCode::NO_CONTENT);
        }
        let (_, b) = get(&app, "/search/recent").await;
        assert!(
            b.starts_with(r#"<ul class="recent-q" role="listbox" aria-label="Recent searches">"#),
            "{b}"
        );
        let pos = |t: &str| b.find(t).unwrap_or_else(|| panic!("{t} in {b}"));
        assert!(pos(r#"data-q="x&amp;y&lt;b&gt;""#) < pos(r#"data-q="one""#));
        assert!(pos(r#"data-q="one""#) < pos(r#"data-q="two""#));
        assert_eq!(b.matches("<li").count(), 3);

        // No session: refused (and nothing stored); cross-site: refused by the request guard.
        let (s, _) = send(&app, post_recent("evil", false, None)).await;
        assert_ne!(s, StatusCode::NO_CONTENT);
        let (s, _) = send(&app, post_recent("evil", true, Some("cross-site"))).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let req = Request::get("/search/recent").body(Body::empty()).unwrap();
        let (s, b) = send(&app, req).await;
        assert_ne!(s, StatusCode::OK, "{b}");
        let (_, b) = get(&app, "/search/recent").await;
        assert!(!b.contains("evil"));
    }

    #[tokio::test]
    async fn gmail_search_failure_shows_the_error_block() {
        let (st, rx) = state();
        drop(rx);
        let app = common::router(st);
        let (s, h) = get(&app, "/search?gmail=1&q=invoice").await;
        assert_eq!(s, StatusCode::OK);
        assert!(h.contains("Gmail search failed:"), "{h}");
        assert!(
            h.contains("Retry") && h.contains("gmail=1&amp;q=invoice"),
            "{h}"
        );
        assert!(h.contains("Gmail results"), "{h}");
    }

    #[tokio::test]
    async fn gmail_search_maps_hits_to_local_rows() {
        let srv = fake::Fake::start().await;
        let raw = b"From: x@a.example\r\nTo: me@gmail.com\r\nSubject: Gmail only hit\r\n\r\nhi\r\n";
        srv.add_message(1, 11, 5001, &["\\Inbox"], raw);
        let (st, rx) = state();
        let app = common::router(st.clone());
        let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
        let timing = Timing {
            idle: Duration::from_millis(500),
            done: Duration::from_millis(500),
            backoff_min: Duration::from_millis(100),
            ..Timing::default()
        };
        // As if synced up to uid 0: the new mail comes in incrementally, no backfill.
        st.db
            .with_conn(|c| {
                email_server::db::threads::set_sync_state(
                    c,
                    "[Gmail]/All Mail",
                    email_server::db::threads::SyncState {
                        uid_validity: 1,
                        last_uid: 0,
                        highest_modseq: 1,
                    },
                )
            })
            .unwrap();
        let worker = tokio::spawn(run_sync_with(st, rx, client, timing));
        let end = tokio::time::Instant::now() + Duration::from_secs(20);
        loop {
            // Non-ASCII goes out as a UTF-8 literal (`CHARSET UTF-8 X-GM-RAW {n+}`).
            let (_, h) = get(&app, "/search?gmail=1&q=M%C3%BCller%20Stra%C3%9Fe").await;
            if h.contains("Gmail only hit") {
                assert!(h.contains(r#"data-thrid="5001""#), "{h}");
                assert!(!h.contains("not stored locally"), "{h}");
                assert!(h.contains("Gmail results"), "{h}");
                assert!(!h.contains("Gmail search failed"), "{h}");
                let cmds = srv.commands();
                assert!(
                    cmds.iter()
                        .any(|c| c.contains("UID SEARCH CHARSET UTF-8 X-GM-RAW {15+}")),
                    "{cmds:?}"
                );
                break;
            }
            assert!(tokio::time::Instant::now() < end, "no rows: {h}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        worker.abort();
    }
}

#[test]
fn did_you_mean_offers_the_nearest_word() {
    use email_server::db::search_suggest::{corrected, did_you_mean};
    with_corpus(|c| {
        // fix3: the ladder's typo step finds `invoice` itself (see `typo_step_corrects_one_edit`);
        // "Did you mean" stays for words two edits away.
        let p = did_you_mean(c, &parse("invocie")).unwrap();
        assert_eq!(p, vec![("invocie".to_string(), "invoice".to_string())]);
        assert_eq!(corrected("invocie from:pat", &p), "invoice from:pat");
        // Known words and gibberish get nothing.
        assert!(did_you_mean(c, &parse("invoice")).unwrap().is_empty());
        assert_eq!(did_you_mean(c, &parse("zzqxv")).unwrap(), vec![]);
    });
}

// Fix WP-3: compounds, digits in "did you mean", relevance in ladder steps 2 and 4.
#[rustfmt::skip]
const WP3: &[Mail] = &[
    // Compound parts in separate words / one compound word.
    Mail { thr: 200, days: 20, name: "Ida", addr: "ida@n.example", subject: "Ihre Abrechnung", body: "die Belegnummer steht oben, Zahlung bitte" },
    Mail { thr: 201, days: 21, name: "Jo", addr: "jo@o.example", subject: "Kundennummer", body: "Lieferadresse folgt" },
    Mail { thr: 202, days: 22, name: "Kai", addr: "kai@p.example", subject: "order12345 shipped", body: "tracking soon" },
    Mail { thr: 203, days: 23, name: "Lu", addr: "lu@q.example", subject: "Steuer", body: "der Bescheid und die Erklaerung" },
    // Step 4: strong old hit vs weak newer hit.
    Mail { thr: 210, days: 31, name: "Mo", addr: "mo@r.example", subject: "Walrus walrus", body: "walrus count" },
    Mail { thr: 211, days: 30, name: "Ned", addr: "ned@s.example", subject: "Notes", body: "a long text where the walrus shows up once among many other words of no interest at all" },
    // Step 2: words in two messages of a thread, strong (subject) vs weak (body), weak newer.
    Mail { thr: 212, days: 41, name: "Ola", addr: "ola@t.example", subject: "Narwhal", body: "narwhal narwhal" },
    Mail { thr: 212, days: 40, name: "Ola", addr: "ola@t.example", subject: "Lagoon", body: "lagoon lagoon" },
    Mail { thr: 213, days: 39, name: "Pia", addr: "pia@u.example", subject: "Misc", body: "long words about many things and a narwhal somewhere in the middle of it all" },
    Mail { thr: 213, days: 38, name: "Pia", addr: "pia@u.example", subject: "Misc", body: "long words about many things and a lagoon somewhere in the middle of it all" },
];

fn with_wp3(f: impl FnOnce(&Connection)) {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        corpus(c);
        for (i, m) in WP3.iter().enumerate() {
            put(c, 900 + i as i64, m);
        }
        f(c);
        Ok(())
    })
    .unwrap();
}

fn ladder_ids(c: &Connection, q: &str) -> (u8, Vec<i64>) {
    let l = search_ladder(c, &parse(q), &[ME.into()], NOW, 50).unwrap();
    (l.step, l.hits.iter().map(|h| h.thread.gm_thrid).collect())
}

#[test]
fn compound_word_finds_its_parts() {
    with_wp3(|c| {
        // A compound nobody wrote is split into two indexed words (ladder step 3).
        let (step, ids) = ladder_ids(c, "Steuerbescheid");
        assert_eq!(step, 3, "{ids:?}");
        assert_eq!(ids, vec![203]);
        let (step, ids) = ladder_ids(c, "Steuererklaerung");
        assert_eq!((step, ids), (3, vec![203]));
        // A joining `s`: `Abrechnungszahlung` = `Abrechnung` + `Zahlung`.
        let (step, ids) = ladder_ids(c, "Abrechnungszahlung");
        assert_eq!((step, ids), (3, vec![200]));
        // Short words are not split.
        assert!(ladder_ids(c, "steuerzz").1.is_empty());
    });
}

#[test]
fn separate_words_find_the_compound() {
    with_wp3(|c| {
        // Step 1 already: `Kunden Nummer` and `Kunde Nummer` match `Kundennummer`.
        assert_eq!(ladder_ids(c, "Kunden Nummer"), (1, vec![201]));
        assert_eq!(ladder_ids(c, "kunden nummer"), (1, vec![201]));
        // Compound and the plain words together still need all words.
        assert!(
            ladder_ids(c, "Kunden Nummer zzz")
                .1
                .iter()
                .all(|t| *t == 201)
        );
    });
}

#[test]
fn did_you_mean_handles_digits() {
    use email_server::db::search_suggest::did_you_mean;
    with_wp3(|c| {
        let p = did_you_mean(c, &parse("inv0ice")).unwrap();
        assert_eq!(p, vec![("inv0ice".to_string(), "invoice".to_string())]);
        let p = did_you_mean(c, &parse("order12354")).unwrap();
        assert_eq!(
            p,
            vec![("order12354".to_string(), "order12345".to_string())]
        );
        // Pure numbers and short mixed tokens get nothing.
        assert!(did_you_mean(c, &parse("12354")).unwrap().is_empty());
        assert!(did_you_mean(c, &parse("a1b")).unwrap().is_empty());
    });
}

#[test]
fn ladder_steps_two_and_four_rank_by_relevance() {
    with_wp3(|c| {
        let (step, ids) = ladder_ids(c, "walrus qqqzzz");
        assert_eq!(step, 4);
        assert!(pos(&ids, 210) < pos(&ids, 211), "strong hit first: {ids:?}");
        let (step, ids) = ladder_ids(c, "narwhal lagoon");
        assert_eq!(step, 2);
        assert_eq!(ids, vec![212, 213]);
    });
}

// fix2: suffix / inner-word match, three-part compounds, joins in longer queries.
#[rustfmt::skip]
const FIX2: &[Mail] = &[
    Mail { thr: 230, days: 15, name: "Rae", addr: "rae@v.example", subject: "Wasser", body: "das Wasser im Kocher, der Deckel ist lose" },
    Mail { thr: 231, days: 16, name: "Sol", addr: "sol@w.example", subject: "Ersatzteil", body: "ein neuer Wasserkocherdeckel kommt" },
    Mail { thr: 232, days: 17, name: "Tom", addr: "tom@x.example", subject: "Bitte", body: "bitte die Kundennummer heute senden" },
    Mail { thr: 233, days: 18, name: "Uli", addr: "uli@y.example", subject: "Hausnummer", body: "falsch eingetragen" },
];

fn fix2_db(f: impl FnOnce(&Connection)) {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        corpus(c);
        for (i, m) in WP3.iter().chain(FIX2).enumerate() {
            put(c, 900 + i as i64, m);
        }
        f(c);
        Ok(())
    })
    .unwrap();
}

#[test]
fn inner_word_finds_compounds_ending_in_it() {
    fix2_db(|c| {
        // `Nummer` alone is in no message: looser step 3 finds words ending in it.
        let (step, mut ids) = ladder_ids(c, "Nummer");
        ids.sort();
        assert_eq!(step, 3);
        assert_eq!(
            ids,
            vec![200, 201, 232, 233],
            "Belegnummer, Kundennummer, Hausnummer"
        );
        // A suffix of a word that is not a compound tail of 3+ letters finds nothing extra.
        assert!(ladder_ids(c, "ummerx").1.is_empty());
    });
}

#[test]
fn three_part_compound_is_split() {
    fix2_db(|c| {
        // Nobody wrote `Wasserkocherdeckel` as one word in 230; its three parts are there.
        let (step, ids) = ladder_ids(c, "Wasserkocherdeckel");
        assert_eq!(step, 1, "231 has the word itself");
        assert_eq!(ids, vec![231]);
        let (step, ids) = ladder_ids(c, "Kocherdeckelwasser");
        assert_eq!((step, ids), (3, vec![230]));
    });
}

#[test]
fn three_words_join_into_one_compound() {
    fix2_db(|c| {
        let (step, mut ids) = ladder_ids(c, "Wasser Kocher Deckel");
        ids.sort();
        assert_eq!(step, 1);
        assert_eq!(ids, vec![230, 231], "parts (230) and the joined word (231)");
    });
}

#[test]
fn long_queries_still_join_adjacent_words() {
    fix2_db(|c| {
        assert_eq!(
            ladder_ids(c, "bitte die Kunden Nummer heute senden"),
            (1, vec![232])
        );
    });
}

// fix3: typo step (5): a word that matches nothing, one edit from an index word, is searched
// corrected (steps 1-3) before "any of the words" (step 4).
#[test]
fn typo_step_corrects_one_edit() {
    with_corpus(|c| {
        let l = search_ladder(c, &parse("invocie"), &[ME.into()], NOW, 50).unwrap();
        let mut ids: Vec<i64> = l.hits.iter().map(|h| h.thread.gm_thrid).collect();
        ids.sort();
        assert_eq!((l.step, ids), (5, vec![13, 14]));
        assert_eq!(
            l.fixed,
            vec![("invocie".to_string(), "invoice".to_string())]
        );
        // Two words, one misspelt: the corrected pair wins over step 4 (any word).
        let l = search_ladder(c, &parse("Quarterly invocie"), &[ME.into()], NOW, 50).unwrap();
        let ids: Vec<i64> = l.hits.iter().map(|h| h.thread.gm_thrid).collect();
        assert_eq!((l.step, ids), (5, vec![14]));
        // Two edits away: nothing (`did_you_mean` may still offer it).
        let l = search_ladder(c, &parse("imvocie"), &[ME.into()], NOW, 50).unwrap();
        assert!(l.hits.is_empty(), "{:?}", l.step);
        // Known words keep their step.
        assert_eq!(ladder_ids(c, "invoice").0, 1);
    });
}
