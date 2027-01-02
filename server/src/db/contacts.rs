//! Recipient suggestions from the `contacts` aggregate (migration 023) of the message cache.

#[cfg(test)]
use std::collections::HashMap;

use std::cmp::Reverse;

use rusqlite::Connection;
use serde::Serialize;

use super::DbResult;
use super::stats;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Contact {
    pub name: String,
    pub email: String,
}

/// `Name <a@b>` / `"Name" <a@b>` / `a@b` → (display name, lowercase address).
pub fn parse_addr(a: &str) -> Option<(String, String)> {
    let a = a.trim();
    let (name, email) = match (a.rfind('<'), a.rfind('>')) {
        (Some(l), Some(r)) if l < r => (a[..l].trim().trim_matches('"').trim(), a[l + 1..r].trim()),
        _ => ("", a),
    };
    (email.contains('@') && !email.contains(char::is_whitespace))
        .then(|| (name.to_string(), email.to_ascii_lowercase()))
}

/// Display name safe to put back into a recipient field: no `;`, `,`, `<>"` or control chars.
fn clean_name(n: &str) -> String {
    let s: String = n
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, ';' | ',' | '<' | '>' | '"'))
        .collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[derive(Default)]
struct Acc {
    name: String,
    score: i64,
    last: i64,
}

/// `%…%` LIKE pattern for `s` with `\` as the escape character.
fn like_pattern(s: &str) -> String {
    let e = s
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{e}%")
}

/// Have I ever written to `addr` (To / Cc of my mail)? Reads `contacts.sent`, which the
/// `messages` triggers keep current (migration 023). Used by triage to tell a person I talk
/// to from a shop, a service or a stranger (zero round 3).
pub fn wrote_to_addr(conn: &Connection, me: &[String], addr: &str) -> DbResult<bool> {
    use rusqlite::OptionalExtension;
    let a = addr.trim().to_ascii_lowercase();
    if a.is_empty() || me.is_empty() {
        return Ok(false);
    }
    stats::ensure(conn, me)?;
    let sent: Option<i64> = conn
        .prepare_cached("SELECT sent FROM contacts WHERE email = ?1")?
        .query_row([&a], |r| r.get(0))
        .optional()?;
    Ok(sent.unwrap_or(0) > 0)
}

/// Contacts matching `q` (substring of name or address), best first. Addresses you sent to
/// weigh 5×, other appearances (sender, to, cc) 1×; recency breaks ties. `own` are excluded.
/// Reads the `contacts` table (migration 023; built for `own` through [`stats::ensure`]).
pub fn suggest(conn: &Connection, q: &str, own: &[String], limit: usize) -> DbResult<Vec<Contact>> {
    let q = q.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    stats::ensure(conn, own)?;
    // Names are matched after cleaning (whitespace collapsed), so the raw name only has to
    // hold the words of `q` in order.
    let words: Vec<&str> = q.split_whitespace().collect();
    let name_like = like_pattern(&words.join(" ")).replace(' ', "%");
    let mut stmt = conn.prepare_cached(
        "SELECT email, name, sent * 5 + recv, last_at FROM contacts
         WHERE email LIKE ?1 ESCAPE '\\' OR name LIKE ?2 ESCAPE '\\'",
    )?;
    let rows = stmt.query_map([like_pattern(&q), name_like], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    let own: Vec<String> = own.iter().map(|o| o.to_ascii_lowercase()).collect();
    // (prefix match, score, recency) first, then the address; computed once per row.
    type Key = (Reverse<bool>, Reverse<i64>, Reverse<i64>);
    let mut v: Vec<(Key, String, String)> = Vec::new();
    for row in rows {
        let (email, name, score, last) = row?;
        if own.contains(&email) {
            continue;
        }
        let name = clean_name(&name);
        let lname = name.to_ascii_lowercase();
        if !email.contains(&q) && !lname.contains(&q) {
            continue;
        }
        // Prefix matches (address or a name word) rank first.
        let prefix = email.starts_with(&q) || lname.split_whitespace().any(|w| w.starts_with(&q));
        v.push((
            (Reverse(prefix), Reverse(score), Reverse(last)),
            email,
            name,
        ));
    }
    if limit == 0 {
        return Ok(Vec::new());
    }
    let cmp = |a: &(Key, String, String), b: &(Key, String, String)| {
        a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1))
    };
    if v.len() > limit {
        v.select_nth_unstable_by(limit - 1, cmp);
        v.truncate(limit);
    }
    v.sort_unstable_by(cmp);
    Ok(v.into_iter()
        .map(|(_, email, name)| Contact { name, email })
        .collect())
}

/// The pre-v20 reader (scan of `messages`), kept to check the new one against.
#[cfg(test)]
fn old_suggest(conn: &Connection, q: &str, own: &[String], limit: usize) -> DbResult<Vec<Contact>> {
    use super::threads::json_vec;
    let q = q.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare_cached(
        "SELECT from_addr, from_name, to_addrs, cc_addrs, received_at FROM messages
         WHERE from_addr LIKE ?1 ESCAPE '\\' OR from_name LIKE ?1 ESCAPE '\\'
            OR to_addrs LIKE ?1 ESCAPE '\\' OR cc_addrs LIKE ?1 ESCAPE '\\'
         ORDER BY received_at DESC LIMIT 5000",
    )?;
    let rows = stmt.query_map([like_pattern(&q)], |r| {
        Ok((
            r.get::<_, String>(0)?,
            json_vec(r.get(2)?),
            json_vec(r.get(3)?),
            r.get::<_, i64>(4)?,
        ))
    })?;
    let own: Vec<String> = own.iter().map(|o| o.to_ascii_lowercase()).collect();
    let mut acc: HashMap<String, Acc> = HashMap::new();
    let mut bump = |name: &str, email: &str, w: i64, at: i64| {
        if own.iter().any(|o| o == email) {
            return;
        }
        let e = acc.entry(email.to_string()).or_default();
        e.score += w;
        e.last = e.last.max(at);
        if e.name.is_empty() {
            e.name = clean_name(name);
        }
    };
    for row in rows {
        let (from, to, cc, at) = row?;
        let from = from.to_ascii_lowercase();
        let sent = own.contains(&from);
        bump("", &from, 1, at);
        for (name, email) in to.iter().chain(&cc).filter_map(|a| parse_addr(a)) {
            bump(
                if sent { &name } else { "" },
                &email,
                if sent { 5 } else { 1 },
                at,
            );
        }
    }
    let mut v: Vec<(String, Acc)> = acc
        .into_iter()
        .filter(|(e, a)| e.contains(&q) || a.name.to_ascii_lowercase().contains(&q))
        .collect();
    // Prefix matches (address or a name word) first, then score, then recency.
    let prefix = |e: &str, a: &Acc| {
        e.starts_with(&q)
            || a.name
                .to_ascii_lowercase()
                .split_whitespace()
                .any(|w| w.starts_with(&q))
    };
    v.sort_by(|(ea, a), (eb, b)| {
        prefix(eb, b)
            .cmp(&prefix(ea, a))
            .then(b.score.cmp(&a.score))
            .then(b.last.cmp(&a.last))
            .then(ea.cmp(eb))
    });
    Ok(v.into_iter()
        .take(limit)
        .map(|(email, a)| Contact {
            name: a.name,
            email,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::db::threads::{Container, NewMessage, upsert_message};

    fn m(id: i64, at: i64, from: &str, fname: &str, to: &[&str]) -> NewMessage {
        NewMessage {
            gm_msgid: id,
            gm_thrid: id,
            imap_uid: id as u32,
            message_id_header: format!("<{id}@t>"),
            from_addr: from.into(),
            from_name: fname.into(),
            to_addrs: to.iter().map(|s| s.to_string()).collect(),
            subject: "s".into(),
            body_text: "b".into(),
            received_at: at,
            ..Default::default()
        }
    }

    #[test]
    fn parses_addresses() {
        assert_eq!(
            parse_addr("\"Ann B\" <A@X.com>"),
            Some(("Ann B".into(), "a@x.com".into()))
        );
        assert_eq!(
            parse_addr("a@x.com"),
            Some((String::new(), "a@x.com".into()))
        );
        assert_eq!(parse_addr("nope"), None);
    }

    #[test]
    fn wrote_to_addr_is_true_only_for_my_recipients() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let me = "me@example.com";
            let own = [me.to_string()];
            upsert_message(c, &m(1, 10, "shop@x.com", "Shop", &[me]), Container::Feed)?;
            upsert_message(
                c,
                &m(2, 20, me, "Me", &["Ann <ann@x.com>"]),
                Container::Done,
            )?;
            assert!(wrote_to_addr(c, &own, "ANN@x.com")?);
            assert!(!wrote_to_addr(c, &own, "shop@x.com")?, "only wrote to me");
            assert!(!wrote_to_addr(c, &own, "nobody@x.com")?);
            assert!(
                !wrote_to_addr(c, &[], "ann@x.com")?,
                "no own address: unknown"
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn ranks_sent_to_first_and_excludes_self() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let me = "me@example.com";
            // ann writes to us thrice; bob only received one mail from us.
            for i in 1..=3 {
                upsert_message(
                    c,
                    &m(i, 100 + i, "ann@x.com", "Ann", &[me]),
                    Container::Feed,
                )?;
            }
            upsert_message(
                c,
                &m(10, 50, me, "Me", &["Bob <bob@x.com>"]),
                Container::Done,
            )?;
            upsert_message(
                c,
                &m(11, 60, "carl@y.com", "Carl", &[me, "Bobby <bobby@z.com>"]),
                Container::Feed,
            )?;
            let own = [me.to_string()];
            let r = suggest(c, "b", &own, 10)?;
            let emails: Vec<_> = r.iter().map(|x| x.email.as_str()).collect();
            assert_eq!(
                emails,
                ["bob@x.com", "bobby@z.com"],
                "sent-to ranks above seen"
            );
            assert_eq!(r[0].name, "Bob");
            assert_eq!(r[1].name, "", "names of mail I did not send are not used");
            upsert_message(
                c,
                &m(
                    12,
                    70,
                    me,
                    "Me",
                    &["\"Eve; evil@x.com, \u{7}Z\" <eve@x.com>"],
                ),
                Container::Done,
            )?;
            let r = suggest(c, "eve@", &own, 10)?;
            assert_eq!(r[0].name, "Eve evil@x.com Z");
            assert!(suggest(c, "me@", &own, 10)?.is_empty(), "own excluded");
            assert!(suggest(c, "", &own, 10)?.is_empty());
            assert_eq!(suggest(c, "ann", &own, 10)?.len(), 1);
            assert_eq!(
                suggest(c, "%", &own, 10)?.len(),
                0,
                "LIKE wildcards escaped"
            );
            Ok(())
        })
        .unwrap();
    }
    fn mc(id: i64, thr: i64, from: &str, to: &[&str], cc: &[&str]) -> NewMessage {
        NewMessage {
            gm_thrid: thr,
            cc_addrs: cc.iter().map(|s| s.to_string()).collect(),
            ..m(id, 1000 + id * 10, from, "Whoever", to)
        }
    }

    /// Varied mail: case variants, "Name <a@b>" and bare recipients, Cc, own mail to
    /// myself, a renamed contact, junk entries and a trashed thread.
    fn seed_varied(c: &mut Connection, me: &str) {
        let rows = [
            mc(1, 1, "Ann@X.com", &[me], &[]),
            mc(2, 1, me, &["\"Ann A.\" <ANN@x.com>"], &["bob@y.com"]),
            mc(3, 2, "bob@y.com", &[me, "Carl <carl@z.com>"], &[]),
            mc(
                4,
                3,
                me,
                &["Carl C <carl@z.com>", "not an address"],
                &["Ann <ann@x.com>"],
            ),
            mc(5, 4, me, &["Me Myself <ME@example.com>", "dora@w.com"], &[]),
            mc(6, 5, "anna@v.com", &["x <y>", me], &["Bob B <BOB@y.com>"]),
            mc(
                7,
                6,
                me,
                &["Ann Newer <ann@x.com>", "Annabel <bel@u.com>"],
                &[],
            ),
            mc(8, 7, "carlos@q.com", &[me], &[]),
            mc(9, 8, me, &["Zed  \t Q <zed@q.com>"], &[]),
        ];
        for r in rows {
            upsert_message(c, &r, Container::Feed).unwrap();
        }
        assert!(crate::db::trash::trash(c, 7).unwrap());
    }

    #[test]
    fn new_matches_old() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let me = "me@example.com";
            seed_varied(c, me);
            let own = [me.to_string()];
            for q in [
                "a", "an", "ann", "ANN", "b", "bob", "carl", "c", "x.com", "@", "q", "zed",
                "newer", "me", "%", "_", "dora", "y", "nobody", " ", "",
            ] {
                assert_eq!(
                    suggest(c, q, &own, 10)?,
                    old_suggest(c, q, &own, 10)?,
                    "q={q}"
                );
            }
            let r = suggest(c, "ann", &own, 10)?;
            assert_eq!(r[0].email, "ann@x.com");
            assert_eq!(r[0].name, "Ann Newer");
            // Improvement: the old prefilter matched the raw header, so "Zed  \t Q" missed.
            assert!(old_suggest(c, "zed q", &own, 10)?.is_empty());
            assert_eq!(suggest(c, "zed q", &own, 10)?[0].name, "Zed Q");
            assert_eq!(suggest(c, "a", &own, 2)?, old_suggest(c, "a", &own, 2)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    #[ignore = "timing; run with --ignored --release"]
    fn suggest_is_fast_at_20k_contacts() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            stats::ensure(c, &["me@example.com".to_string()])?;
            c.execute_batch(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 20000)
                 INSERT INTO contacts (email, name, sent, recv, last_at)
                 SELECT 'person' || i || '@host' || (i % 97) || '.example',
                        'Person ' || i, i % 3, i % 7, i FROM n",
            )?;
            for q in ["per", "person12", "host5", "zzz"] {
                suggest(c, q, &[], 8)?;
                let t = std::time::Instant::now();
                for _ in 0..20 {
                    suggest(c, q, &[], 8)?;
                }
                eprintln!("{q}: {:?} per call", t.elapsed() / 20);
            }
            Ok(())
        })
        .unwrap();
    }
}
