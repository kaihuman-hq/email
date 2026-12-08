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
