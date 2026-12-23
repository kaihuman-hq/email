//! v20 WP-A: builds a synthetic mailbox (60k threads, 150k messages) in a temp SQLite file and
//! prints the time of the queries behind a container page, the sidebar, search and contact
//! suggest. Run: `cargo run --release -p email-server --example bench_db [threads]`.

use std::time::Instant;

use email_server::db::filters::{Filters, ListFilter};
use email_server::db::search_query;
use email_server::db::threads::{self, Container};
use email_server::db::{Db, DbResult, categories, contacts, delete_log, sender_counts, stats};
use rusqlite::{Connection, params};

const ME: &str = "me@mine.example";
const WORDS: &[&str] = &[
    "invoice", "meeting", "report", "update", "release", "project", "review", "budget", "travel",
    "order", "shipping", "account", "weekly", "notes", "plan", "draft", "team", "launch", "agenda",
    "summary", "question", "photo", "family", "dinner", "ticket", "build", "deploy", "issue",
];
/// Text that 8% of messages carry (search hit rate).
const NEEDLE: &str = "zebrafish";

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Skewed sender pick: a few heavy senders, a long tail (3000 addresses).
fn sender(r: &mut Rng) -> String {
    let x = r.below(1000);
    let i = if x < 300 {
        r.below(10)
    } else if x < 700 {
        10 + r.below(200)
    } else {
        210 + r.below(2790)
    };
    format!("sender{i}@domain{}.example", i % 400)
}

fn build(c: &mut Connection, n_threads: i64) -> DbResult<()> {
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let containers = [
        "screener",
        "needs-answer",
        "waiting",
        "feed",
        "paper-trail",
        "done",
    ];
    let tx = c.transaction()?;
    {
        let mut t = tx.prepare(
            "INSERT INTO threads (gm_thrid, subject, snippet, last_message_at, container, unread_count, trashed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        let mut m = tx.prepare(
            "INSERT INTO messages (gm_msgid, gm_thrid, imap_uid, message_id_header, from_addr, from_name,
                to_addrs, cc_addrs, subject, body_text, labels_json, is_read, has_attachments,
                received_at, headers_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, '[]', ?8, ?9, '[]', ?10, ?11, ?12, ?13)",
        )?;
        let mut u = tx.prepare(
            "UPDATE threads SET last_message_at = ?2, unread_count = ?3 WHERE gm_thrid = ?1",
        )?;
        let mut l =
            tx.prepare("INSERT OR IGNORE INTO thread_labels (gm_thrid, label) VALUES (?1, ?2)")?;
        let mut msgid = 1i64;
        let base = 1_700_000_000i64;
        for thr in 1..=n_threads {
            // 2.5 messages per thread on average.
            let n = 1 + (r.below(4) as i64);
            let subject = format!(
                "{} {} {thr}",
                WORDS[r.below(28) as usize],
                WORDS[r.below(28) as usize]
            );
            let container = containers[(r.below(100) as usize * 6 / 100).min(5)];
            let container = if r.below(10) < 6 { "done" } else { container };
            let at0 = base + thr * 600;
            let trashed = (r.below(200) == 0).then_some(at0);
            let from = sender(&mut r);
            t.execute(params![thr, subject, "snippet", at0, container, 0, trashed])?;
            let mut unread = 0;
            for k in 0..n {
                let mine = r.below(5) == 0;
                let (f, to) = if mine {
                    (
                        ME.to_string(),
                        format!("[\"Peer {k} <{}>\"]", sender(&mut r)),
                    )
                } else {
                    (from.clone(), format!("[\"{ME}\"]"))
                };
                let mut body = String::new();
                for _ in 0..40 {
                    body.push_str(WORDS[r.below(28) as usize]);
                    body.push(' ');
                }
                if r.below(100) < 8 {
                    body.push_str(NEEDLE);
                }
                let read = r.below(10) != 0;
                if !read {
                    unread += 1;
                }
                let headers = if r.below(3) == 0 {
                    r#"{"list-unsubscribe":"<https://u.example>"}"#
                } else {
                    "{}"
                };
                m.execute(params![
                    msgid,
                    thr,
                    msgid,
                    format!("<{msgid}@bench>"),
                    f,
                    "Name",
                    to,
                    subject,
                    body,
                    read,
                    r.below(20) == 0,
                    at0 + k * 60,
                    headers
                ])?;
                msgid += 1;
            }
            u.execute(params![thr, at0 + (n - 1) * 60, unread])?;
            if r.below(10) == 0 {
                l.execute(params![thr, format!("label{}", r.below(30))])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

fn time<T>(label: &str, runs: u32, mut f: impl FnMut() -> DbResult<T>) -> DbResult<f64> {
    f()?; // warm
    let t = Instant::now();
    for _ in 0..runs {
        f()?;
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0 / f64::from(runs);
    println!("| {label} | {ms:.2} |");
    Ok(ms)
}

fn main() -> anyhow::Result<()> {
    let n: i64 = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(60_000);
    let dir = std::env::temp_dir().join(format!("bench_db_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let db = Db::open(&dir.join("bench.sqlite3"))?;
    let me = vec![ME.to_string()];
    let t = Instant::now();
    db.with_conn(|c| build(c, n))?;
    let msgs: i64 =
        db.with_conn(|c| Ok(c.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))?))?;
    println!(
        "built {n} threads, {msgs} messages in {:.1} s",
        t.elapsed().as_secs_f64()
    );
    let t = Instant::now();
    db.with_conn(|c| stats::rebuild_now(c, &me))?;
    println!(
        "stats::rebuild {:.0} ms\n",
        t.elapsed().as_secs_f64() * 1000.0
    );

    println!("| query | ms |\n|---|---|");
    db.with_conn(|c| {
        let none = ListFilter::none();
        let unread = ListFilter { filters: Filters::parse("unread"), now: 1_800_000_000, known: Vec::new() };
        let mut page = 0.0;
        page += time("container list (Done, 100)", 20, || threads::list_container_filtered(c, Container::Done, &none, 100, 0))?;
        page += time("container count (Done)", 20, || threads::count_container_filtered(c, Container::Done, &none))?;
        let rows = threads::list_container_filtered(c, Container::Done, &none, 100, 0)?;
        let ids: Vec<i64> = rows.iter().map(|r| r.gm_thrid).collect();
        let addrs: Vec<String> = ids
            .iter()
            .map(|id| c.query_row("SELECT from_addr FROM messages WHERE gm_thrid = ?1 LIMIT 1", [id], |r| r.get(0)))
            .collect::<Result<_, _>>()?;
        let a: Vec<&str> = addrs.iter().map(String::as_str).collect();
        page += time("row meta (100 threads)", 20, || {
            let mut s = c.prepare_cached(
                "SELECT from_name, from_addr, has_attachments, labels_json, message_id_header
                 FROM messages WHERE gm_thrid = ?1 ORDER BY received_at DESC, id DESC",
            )?;
            for id in &ids {
                let _: Vec<String> = s.query_map([id], |r| r.get(1))?.collect::<Result<_, _>>()?;
            }
            Ok(())
        })?;
        page += time("sender_counts::counts (page)", 20, || sender_counts::counts(c, &a))?;
        page += time("categories::resolve_many (page)", 20, || categories::resolve_many(c, &a))?;
        page += time("delete_log::propose (page)", 20, || delete_log::propose(c, &me, &ids, 1_800_000_000))?;
        time("container list unread filter", 20, || threads::list_container_filtered(c, Container::Done, &unread, 100, 0))?;
        let side = time("sidebar (counts, unread, needs, labels, todo, zero)", 20, || {
            threads::container_counts_unread(c)?;
            let _: i64 = c.query_row(
                "SELECT COUNT(*) FROM threads INDEXED BY idx_threads_needs_action WHERE needs_action = 1 AND container != 'done' AND trashed_at IS NULL",
                [],
                |r| r.get(0),
            )?;
            email_server::db::workflow::list_labels(c)?;
            email_server::db::thread_state::todo_counts(c)?;
            email_server::db::zero::open_count(c)
        })?;
        println!("| **container page + sidebar** | **{:.2}** |", page + side);
        let me2 = me.clone();
        for (label, q) in [
            ("search text (8%)", NEEDLE.to_string()),
            ("search text (8%) best (default)", format!("{NEEDLE} sort:best")),
            ("search text (8%) newest", format!("{NEEDLE} sort:newest")),
            ("search 2 words best", "invoice meeting".to_string()),
            ("search operators (from: is:unread)", "from:sender3@domain3.example is:unread".to_string()),
            ("search has:attachment", "has:attachment".to_string()),
        ] {
            let parsed = search_query::parse(&q);
            time(label, 10, || email_server::db::search::search(c, &parsed, &me2, 1_800_000_000, 100))?;
        }
        // Ladder miss: steps 1-4 all run (`invoice` is in ~3/4 of the messages, `zzz` in none).
        let miss = search_query::parse("invoice zzz");
        time("search ladder miss (4 steps, target < 60)", 10, || email_server::db::search::search_ladder(c, &miss, &me2, 1_800_000_000, 100))?;
        let typo = search_query::parse("invocie");
        time("did you mean (miss, target < 80)", 10, || {
            email_server::db::search::search_ladder(c, &typo, &me2, 1_800_000_000, 100)?;
            email_server::db::search_suggest::did_you_mean(c, &typo)
        })?;
        let two = search_query::parse("review budget");
        time("search ladder (2 common words)", 10, || email_server::db::search::search_ladder(c, &two, &me2, 1_800_000_000, 100))?;
        // Fix WP-3: a compound of two common words (ladder step 3 split) and a step-2 hit.
        let comp = search_query::parse("reportbudget");
        time("search ladder compound split (step 3)", 10, || email_server::db::search::search_ladder(c, &comp, &me2, 1_800_000_000, 100))?;
        // fix2: `best` is exact for very common words (cutoff, not capped). `now` = an hour after
        // the newest mail (the lines above use a `now` two years later, where every thread is old).
        let now_real = 1_700_000_000 + n * 600 + 3600;
        for (label, q) in [
            ("search best, word in ~80% of mail (exact)", "invoice"),
            ("search best, 2 common words (exact)", "invoice meeting"),
            ("search best, 3 common words (exact)", "report budget team"),
        ] {
            let p = search_query::parse(q);
            time(label, 10, || email_server::db::search::search(c, &p, &me2, now_real, 100))?;
        }
        // The bench inserts rows directly: backfill every message, as after migration 032.
        c.execute("INSERT OR REPLACE INTO app_kv VALUES ('vocab_words_hi', (SELECT max(id) FROM messages))", [])?;
        let t = Instant::now();
        while !email_server::db::vocab_words::backfill(c, 2000)? {}
        println!("| vocab_words backfill (all messages, once) | {:.2} |", t.elapsed().as_secs_f64() * 1000.0);
        for (label, q) in [
            ("search ladder suffix (step 3, `shipping` for `pping`)", "pping"),
            ("search ladder 3-part compound (step 3)", "reportbudgetteam"),
            ("search 6 words with joins", "please send the invoice meeting notes"),
        ] {
            let p = search_query::parse(q);
            time(label, 10, || email_server::db::search::search_ladder(c, &p, &me2, now_real, 100))?;
        }
        let p = search_query::parse("invoice");
        let key = email_server::db::search_snap::page(c, "invoice", &p, &me2, now_real, "", 0, 100)?.key;
        time("search snapshot page 1 (200 ids ranked)", 10, || email_server::db::search_snap::page(c, "invoice", &p, &me2, now_real, "", 0, 100))?;
        time("search snapshot tail (n=100)", 10, || email_server::db::search_snap::page(c, "invoice", &p, &me2, now_real, &key, 100, 100))?;
        // fix3: exact `best` when all matching mail is old (no date cutoff: `top_bound`).
        for (label, q) in [
            ("search best, word in ~80% of mail, all mail old (exact, target < 80)", "invoice"),
            ("search best, 2 common words, all mail old (exact, target < 80)", "invoice meeting"),
        ] {
            let p = search_query::parse(q);
            time(label, 10, || email_server::db::search::search(c, &p, &me2, 1_800_000_000, 100))?;
        }
        let t5 = search_query::parse("invocie meeting");
        time("search ladder typo step (`invocie meeting`)", 10, || email_server::db::search::search_ladder(c, &t5, &me2, now_real, 100))?;
        let s2 = search_query::parse("zebrafish 59999");
        time("search ladder step 2 (ranked)", 10, || email_server::db::search::search_ladder(c, &s2, &me2, 1_800_000_000, 100))?;
        time("contacts::suggest (\"sen\")", 50, || contacts::suggest(c, "sen", &me, 8))?;
        time("contacts::suggest (\"peer\")", 50, || contacts::suggest(c, "peer", &me, 8))?;
        time("categories::list_senders", 5, || {
            categories::list_senders(c, &me, &categories::Filter::default(), 200)
        })?;
        time("delete_log::wrote_to", 20, || delete_log::wrote_to(c, &me))?;
        // Agent tools (WP-C): one page of shaped search results, one shaped thread.
        let cfg = email_server::config::Config::from_toml_str(
            "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@mine.example\"\n",
        )
        .expect("bench config");
        time("agent search_mail (25 shaped hits, target < 60)", 10, || {
            email_server::agent::ops_read::search_mail(
                c,
                &cfg,
                email_server::agent::ops_read::SearchArgs {
                    query: NEEDLE.into(),
                    cursor: None,
                },
                now_real,
            )
        })?;
        let tid: i64 = c.query_row("SELECT gm_thrid FROM threads LIMIT 1 OFFSET 1000", [], |r| r.get(0))?;
        time("agent get_thread (target < 30)", 20, || {
            email_server::agent::ops_read::get_thread(
                c,
                &cfg,
                email_server::agent::ops_read::ThreadArgs { thread: tid.to_string() },
            )
        })?;
        Ok(())
    })?;
    drop(db);
    if std::env::var_os("BENCH_KEEP").is_some() {
        println!("\nkept {}", dir.display());
    } else {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Ok(())
}
