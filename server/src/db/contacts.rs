//! Recipient suggestions mined from the local message cache.

use std::collections::HashMap;

use rusqlite::Connection;
use serde::Serialize;

use super::DbResult;
use super::threads::json_vec;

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

#[derive(Default)]
struct Acc {
    name: String,
    score: i64,
    last: i64,
}

/// Contacts matching `q` (substring of name or address), best first. Addresses you sent to
/// weigh 5×, other appearances (sender, to, cc) 1×; recency breaks ties. `own` are excluded.
pub fn suggest(conn: &Connection, q: &str, own: &[String], limit: usize) -> DbResult<Vec<Contact>> {
    let q = q.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let like = format!(
        "%{}%",
        q.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let mut stmt = conn.prepare_cached(
        "SELECT from_addr, from_name, to_addrs, cc_addrs, received_at FROM messages
         WHERE from_addr LIKE ?1 ESCAPE '\\' OR from_name LIKE ?1 ESCAPE '\\'
            OR to_addrs LIKE ?1 ESCAPE '\\' OR cc_addrs LIKE ?1 ESCAPE '\\'
         ORDER BY received_at DESC LIMIT 5000",
    )?;
    let rows = stmt.query_map([like], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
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
        let (from, from_name, to, cc, at) = row?;
        let from = from.to_ascii_lowercase();
        let sent = own.contains(&from);
        // Names are only trusted from mail I sent: a sender picks its own display name.
        let _ = from_name;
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
}
