//! Contacts CSV: aggregation from the message cache, quoting and formula-injection guard.

use std::collections::HashMap;

use rusqlite::Connection;

use crate::db::DbResult;
use crate::db::contacts::parse_addr;
use crate::db::threads::json_vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Senders,
    Recipients,
    All,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "senders" => Some(Self::Senders),
            "recipients" => Some(Self::Recipients),
            "all" | "" => Some(Self::All),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactRow {
    pub address: String,
    pub name: String,
    pub count: i64,
    pub last: i64,
}

/// One cell: formula-injection guard (`= + - @` and tab/CR get a leading `'`), then RFC 4180
/// quoting when the cell holds a comma, quote or line break.
pub fn cell(s: &str) -> String {
    let mut v = s.to_string();
    if v.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        v.insert(0, '\'');
    }
    if v.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v
    }
}

pub const HEADER: &str = "address,name,count,last_date\r\n";

pub fn line(r: &ContactRow) -> String {
    let date = crate::web::templates::fmt_time(r.last);
    format!(
        "{},{},{},{}\r\n",
        cell(&r.address),
        cell(&r.name),
        r.count,
        &date[..10]
    )
}

/// Contacts by number of appearances (most first). `senders` count From, `recipients` To/Cc.
/// Addresses in `own` are skipped.
pub fn contacts(conn: &Connection, kind: Kind, own: &[String]) -> DbResult<Vec<ContactRow>> {
    let own: Vec<String> = own.iter().map(|o| o.to_ascii_lowercase()).collect();
    let mut stmt = conn.prepare(
        "SELECT from_addr, from_name, to_addrs, cc_addrs, received_at FROM messages
         ORDER BY received_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            json_vec(r.get(2)?),
            json_vec(r.get(3)?),
            r.get::<_, i64>(4)?,
        ))
    })?;
    let mut acc: HashMap<String, ContactRow> = HashMap::new();
    let mut bump = |name: &str, email: &str, at: i64| {
        if own.iter().any(|o| o == email) {
            return;
        }
        let e = acc.entry(email.to_string()).or_insert_with(|| ContactRow {
            address: email.to_string(),
            name: String::new(),
            count: 0,
            last: 0,
        });
        e.count += 1;
        e.last = e.last.max(at);
        if e.name.is_empty() {
            e.name = name.to_string(); // newest first, so the most recent name wins
        }
    };
    for row in rows {
        let (from, from_name, to, cc, at) = row?;
        if kind != Kind::Recipients {
            bump(&from_name, &from.to_ascii_lowercase(), at);
        }
        if kind != Kind::Senders {
            for (name, email) in to.iter().chain(&cc).filter_map(|a| parse_addr(a)) {
                bump(&name, &email, at);
            }
        }
    }
    let mut v: Vec<ContactRow> = acc.into_values().collect();
    v.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then(b.last.cmp(&a.last))
            .then(a.address.cmp(&b.address))
    });
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::db::threads::{Container, NewMessage, upsert_message};

    #[test]
    fn quotes_and_guards_formulas() {
        assert_eq!(cell("plain"), "plain");
        assert_eq!(cell("a,b"), "\"a,b\"");
        assert_eq!(cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(cell("two\nlines"), "\"two\nlines\"");
        for f in ["=1+1", "+1", "-1", "@SUM(A1)"] {
            assert_eq!(cell(f), format!("'{f}"));
        }
        assert_eq!(cell("=A,B"), "\"'=A,B\"");
    }

    #[test]
    fn aggregates_by_kind_and_excludes_own() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let m = |id: i64, from: &str, name: &str, to: &[&str], at: i64| NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<{id}@t>"),
                from_addr: from.into(),
                from_name: name.into(),
                to_addrs: to.iter().map(|s| s.to_string()).collect(),
                subject: "s".into(),
                body_text: "b".into(),
                received_at: at,
                ..Default::default()
            };
            upsert_message(
                c,
                &m(1, "Ann@x.com", "Ann", &["Me <me@e.com>"], 86_400),
                Container::Feed,
            )?;
            upsert_message(
                c,
                &m(2, "ann@x.com", "Ann B", &["me@e.com"], 172_800),
                Container::Feed,
            )?;
            upsert_message(
                c,
                &m(3, "me@e.com", "Me", &["Bob <bob@x.com>"], 100),
                Container::Done,
            )?;
            let own = ["ME@e.com".to_string()];
            let s = contacts(c, Kind::Senders, &own)?;
            assert_eq!(s.len(), 1);
            assert_eq!(
                (s[0].address.as_str(), s[0].name.as_str(), s[0].count),
                ("ann@x.com", "Ann B", 2)
            );
            assert_eq!(line(&s[0]), "ann@x.com,Ann B,2,1970-01-03\r\n");
            let r = contacts(c, Kind::Recipients, &own)?;
            assert_eq!(
                r.iter().map(|x| x.address.as_str()).collect::<Vec<_>>(),
                ["bob@x.com"]
            );
            assert_eq!(contacts(c, Kind::All, &own)?.len(), 2);
            Ok(())
        })
        .unwrap();
    }
}
