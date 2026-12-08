//! Quick filters on top of any thread list (`?f=unread,attach,…`). Parsed once per request
//! and turned into an SQL fragment that the list queries AND into their `WHERE`, so the
//! page limit applies after filtering.
//!
//! Tokens: `unread`, `read`, `attach` (has attachment), `known` (a sender I have sent mail
//! to or one with an allow sender rule), `old` (last message older than two weeks), `day`
//! (last 24 h), `needs` (needs you). Unknown tokens are ignored; `unread`/`read` and
//! `old`/`day` exclude each other (the later one wins).

use rusqlite::Connection;
use rusqlite::types::Value;

use super::DbResult;

/// One quick filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    Unread,
    Read,
    Attach,
    Known,
    Old,
    Day,
    Needs,
}

impl Filter {
    /// Display order (chips, canonical URL order).
    pub const ALL: [Filter; 7] = [
        Filter::Unread,
        Filter::Read,
        Filter::Attach,
        Filter::Known,
        Filter::Old,
        Filter::Day,
        Filter::Needs,
    ];

    pub fn token(self) -> &'static str {
        match self {
            Filter::Unread => "unread",
            Filter::Read => "read",
            Filter::Attach => "attach",
            Filter::Known => "known",
            Filter::Old => "old",
            Filter::Day => "day",
            Filter::Needs => "needs",
        }
    }

    pub fn from_token(s: &str) -> Option<Self> {
        Filter::ALL.into_iter().find(|f| f.token() == s.trim())
    }

    /// The filter this one cannot be combined with.
    pub fn exclusive(self) -> Option<Self> {
        match self {
            Filter::Unread => Some(Filter::Read),
            Filter::Read => Some(Filter::Unread),
            Filter::Old => Some(Filter::Day),
            Filter::Day => Some(Filter::Old),
            _ => None,
        }
    }
}

/// A set of active filters (no duplicates, never both of an exclusive pair).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filters(Vec<Filter>);

impl Filters {
    /// Parse `unread,attach` (comma or space separated). Unknown tokens are ignored.
    pub fn parse(s: &str) -> Self {
        let mut f = Filters::default();
        for t in s.split([',', ' ']).filter_map(Filter::from_token) {
            f.add(t);
        }
        f
    }

    fn add(&mut self, f: Filter) {
        if let Some(x) = f.exclusive() {
            self.0.retain(|y| *y != x);
        }
        if !self.0.contains(&f) {
            self.0.push(f);
        }
    }

    pub fn has(&self, f: Filter) -> bool {
        self.0.contains(&f)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// These filters with `f` switched (turning one on drops its exclusive partner).
    pub fn toggled(&self, f: Filter) -> Self {
        let mut out = self.clone();
        if out.has(f) {
            out.0.retain(|y| *y != f);
        } else {
            out.add(f);
        }
        out
    }

    /// Canonical `f` value (display order), empty when none.
    pub fn param(&self) -> String {
        Filter::ALL
            .into_iter()
            .filter(|f| self.has(*f))
            .map(Filter::token)
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// Filters plus what their SQL needs: the clock and, for `known`, the known senders.
#[derive(Debug, Clone, Default)]
pub struct ListFilter {
    pub filters: Filters,
    pub now: i64,
    /// Lowercase addresses and `@domain` patterns (only loaded when `known` is on).
    pub known: Vec<String>,
}

const DAY: i64 = 86_400;

impl ListFilter {
    /// No filtering.
    pub fn none() -> Self {
        Self::default()
    }

    /// Build for a request; `me` = my identity addresses (excluded from known senders).
    pub fn load(conn: &Connection, filters: Filters, me: &[String], now: i64) -> DbResult<Self> {
        let known = if filters.has(Filter::Known) {
            known_senders(conn, me)?
        } else {
            Vec::new()
        };
        Ok(Self {
            filters,
            now,
            known,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.filters.is_empty()
    }

    /// ` AND (…)` for thread alias `t`, with numbered parameters starting at `?{first}`;
    /// empty with no filters. Append the returned values after the query's own parameters.
    pub fn sql(&self, t: &str, first: usize) -> (String, Vec<Value>) {
        let mut out = String::new();
        let mut vals: Vec<Value> = Vec::new();
        let p = |v: Value, vals: &mut Vec<Value>| {
            vals.push(v);
            format!("?{}", first + vals.len() - 1)
        };
        for f in Filter::ALL.into_iter().filter(|f| self.filters.has(*f)) {
            let cond = match f {
                Filter::Unread => format!("{t}.unread_count > 0"),
                Filter::Read => format!("{t}.unread_count = 0"),
                Filter::Attach => format!(
                    "EXISTS (SELECT 1 FROM messages fm WHERE fm.gm_thrid = {t}.gm_thrid
                     AND fm.has_attachments = 1)"
                ),
                Filter::Known => {
                    let json = serde_json::to_string(&self.known).unwrap_or_else(|_| "[]".into());
                    let k = p(Value::Text(json), &mut vals);
                    format!(
                        "EXISTS (SELECT 1 FROM messages fm WHERE fm.gm_thrid = {t}.gm_thrid
                         AND (lower(fm.from_addr) IN (SELECT value FROM json_each({k}))
                           OR '@' || substr(lower(fm.from_addr), instr(fm.from_addr, '@') + 1)
                              IN (SELECT value FROM json_each({k}))))"
                    )
                }
                Filter::Old => {
                    let x = p(Value::Integer(self.now - 14 * DAY), &mut vals);
                    format!("{t}.last_message_at < {x}")
                }
                Filter::Day => {
                    let x = p(Value::Integer(self.now - DAY), &mut vals);
                    format!("{t}.last_message_at >= {x}")
                }
                Filter::Needs => format!("{t}.needs_action = 1"),
            };
            out.push_str(" AND (");
            out.push_str(&cond);
            out.push(')');
        }
        (out, vals)
    }
}

/// Senders I know: every address I have sent mail to (To / Cc of my messages, i.e.
/// `contacts.sent > 0`, migration 023) plus the patterns of allow sender rules (`a@b.c` or
/// `@domain`). My own addresses are left out.
pub fn known_senders(conn: &Connection, me: &[String]) -> DbResult<Vec<String>> {
    let me: Vec<String> = me.iter().map(|m| m.trim().to_ascii_lowercase()).collect();
    let mut out: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    if me.iter().any(|m| !m.is_empty()) {
        super::stats::ensure(conn, &me)?;
        let mut stmt = conn.prepare_cached("SELECT email FROM contacts WHERE sent > 0")?;
        for e in stmt.query_map([], |r| r.get::<_, String>(0))? {
            out.insert(e?);
        }
    }
    let mut stmt =
        conn.prepare_cached("SELECT pattern FROM sender_rules WHERE action = 'allow'")?;
    for p in stmt.query_map([], |r| r.get::<_, String>(0))? {
        out.insert(p?.to_ascii_lowercase());
    }
    Ok(out.into_iter().filter(|a| !me.contains(a)).collect())
}

/// The pre-v20 reader (scan of my messages), kept to check the new one against.
#[cfg(test)]
fn old_known_senders(conn: &Connection, me: &[String]) -> DbResult<Vec<String>> {
    use super::contacts::parse_addr;
    use super::threads::json_vec;
    let me: Vec<String> = me.iter().map(|m| m.trim().to_ascii_lowercase()).collect();
    let mut out: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mine = serde_json::to_string(&me).unwrap_or_else(|_| "[]".into());
    let mut stmt = conn.prepare_cached(
        "SELECT to_addrs, cc_addrs FROM messages
         WHERE lower(from_addr) IN (SELECT value FROM json_each(?1))",
    )?;
    let rows = stmt.query_map([mine], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (to, cc) = row?;
        for a in json_vec(to).into_iter().chain(json_vec(cc)) {
            if let Some((_, email)) = parse_addr(&a) {
                out.insert(email);
            }
        }
    }
    let mut stmt =
        conn.prepare_cached("SELECT pattern FROM sender_rules WHERE action = 'allow'")?;
    for p in stmt.query_map([], |r| r.get::<_, String>(0))? {
        out.insert(p?.to_ascii_lowercase());
    }
    Ok(out.into_iter().filter(|a| !me.contains(a)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::threads::{NewMessage, upsert_message};
    use crate::db::{Container, Db};

    #[test]
    fn parse_ignores_unknown_and_keeps_pairs_exclusive() {
        let f = Filters::parse("unread,bogus,attach");
        assert!(f.has(Filter::Unread) && f.has(Filter::Attach));
        assert_eq!(f.param(), "unread,attach");
        assert_eq!(Filters::parse("read,unread").param(), "unread");
        assert_eq!(Filters::parse("day, old ,needs").param(), "old,needs");
        assert_eq!(
            Filters::parse("needs,unread,unread").param(),
            "unread,needs"
        );
        assert!(Filters::parse("").is_empty());
        assert!(Filters::parse("x,,y").is_empty());
    }

    #[test]
    fn toggled_adds_removes_and_swaps_partner() {
        let f = Filters::parse("unread,known");
        assert_eq!(f.toggled(Filter::Unread).param(), "known");
        assert_eq!(f.toggled(Filter::Read).param(), "read,known");
        assert_eq!(f.toggled(Filter::Day).param(), "unread,known,day");
        assert_eq!(
            Filters::parse("day").toggled(Filter::Old).param(),
            "old",
            "old replaces day"
        );
    }

    #[test]
    fn sql_numbers_parameters_from_first() {
        let lf = ListFilter {
            filters: Filters::parse("old,unread,known"),
            now: 1_000_000,
            known: vec!["a@x.com".into()],
        };
        let (sql, vals) = lf.sql("t", 3);
        assert!(sql.starts_with(" AND (t.unread_count > 0)"), "{sql}");
        assert!(
            sql.contains("json_each(?3)") && sql.contains("t.last_message_at < ?4"),
            "{sql}"
        );
        assert_eq!(
            vals,
            vec![
                Value::Text("[\"a@x.com\"]".into()),
                Value::Integer(1_000_000 - 14 * DAY)
            ]
        );
        assert_eq!(ListFilter::none().sql("t", 1), (String::new(), vec![]));
    }

    fn msg(
        c: &mut Connection,
        msgid: i64,
        thrid: i64,
        from: &str,
        to: &[&str],
        at: i64,
        attach: bool,
    ) {
        let m = NewMessage {
            gm_msgid: msgid,
            gm_thrid: thrid,
            imap_uid: msgid as u32,
            from_addr: from.into(),
            to_addrs: to.iter().map(|s| s.to_string()).collect(),
            received_at: at,
            has_attachments: attach,
            ..Default::default()
        };
        upsert_message(c, &m, Container::Feed).unwrap();
    }

    fn ids(c: &Connection, lf: &ListFilter) -> Vec<i64> {
        let (frag, vals) = lf.sql("t", 1);
        let mut stmt = c
            .prepare(&format!(
                "SELECT t.gm_thrid FROM threads t WHERE 1 = 1{frag} ORDER BY t.gm_thrid"
            ))
            .unwrap();
        stmt.query_map(rusqlite::params_from_iter(vals), |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn each_filter_selects_the_right_threads() {
        let db = Db::open_in_memory().unwrap();
        let now = 10_000_000;
        db.with_conn(|c| {
            // 1: I wrote to friend@x.com, who answered (known, recent, read).
            msg(
                c,
                1,
                1,
                "me@gmail.com",
                &["Friend <Friend@x.com>"],
                now - 100,
                false,
            );
            msg(c, 2, 1, "friend@x.com", &["me@gmail.com"], now - 50, false);
            // 2: stranger, old, with attachment.
            msg(
                c,
                3,
                2,
                "stranger@y.com",
                &["me@gmail.com"],
                now - 30 * DAY,
                true,
            );
            // 3: allowed domain by rule, 3 days old.
            msg(
                c,
                4,
                3,
                "news@allowed.org",
                &["me@gmail.com"],
                now - 3 * DAY,
                false,
            );
            c.execute(
                "INSERT INTO sender_rules (pattern, action, target_container, created_at)
                 VALUES ('@allowed.org', 'allow', 'feed', 0)",
                [],
            )?;
            c.execute("UPDATE messages SET is_read = 1 WHERE gm_thrid = 1", [])?;
            c.execute("UPDATE threads SET unread_count = 0 WHERE gm_thrid = 1", [])?;
            c.execute("UPDATE threads SET needs_action = 1 WHERE gm_thrid = 3", [])?;
            let me = vec!["me@gmail.com".to_string()];
            let lf = |s: &str| ListFilter::load(c, Filters::parse(s), &me, now).unwrap();
            assert_eq!(ids(c, &lf("")), vec![1, 2, 3]);
            assert_eq!(ids(c, &lf("unread")), vec![2, 3]);
            assert_eq!(ids(c, &lf("read")), vec![1]);
            assert_eq!(ids(c, &lf("attach")), vec![2]);
            assert_eq!(ids(c, &lf("known")), vec![1, 3]);
            assert_eq!(ids(c, &lf("old")), vec![2]);
            assert_eq!(ids(c, &lf("day")), vec![1]);
            assert_eq!(ids(c, &lf("needs")), vec![3]);
            assert_eq!(ids(c, &lf("known,unread")), vec![3]);
            assert_eq!(ids(c, &lf("known,day")), vec![1]);
            assert_eq!(
                known_senders(c, &me)?,
                vec!["@allowed.org".to_string(), "friend@x.com".to_string()]
            );
            Ok(())
        })
        .unwrap();
    }
    #[test]
    fn known_senders_match_old() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let rows: [(i64, &str, &[&str], &[&str]); 5] = [
                (1, "Me@Gmail.com", &["\"Ann A.\" <ANN@x.com>", "junk"], &["bob@y.com"]),
                (2, "me@gmail.com", &["Carl <carl@z.com>", "ME@gmail.com"], &["x <y>"]),
                (3, "ann@x.com", &["me@gmail.com", "Dora <dora@w.com>"], &[]),
                (4, "me@gmail.com", &["Eve <eve@v.com>"], &[]),
                (5, "bob@y.com", &["me@gmail.com"], &["gina@t.com"]),
            ];
            for (id, from, to, cc) in rows {
                let m = NewMessage {
                    gm_msgid: id,
                    gm_thrid: id,
                    imap_uid: id as u32,
                    message_id_header: format!("<{id}@t>"),
                    from_addr: from.into(),
                    to_addrs: to.iter().map(|s| s.to_string()).collect(),
                    cc_addrs: cc.iter().map(|s| s.to_string()).collect(),
                    subject: "s".into(),
                    body_text: "b".into(),
                    received_at: 100 + id,
                    ..Default::default()
                };
                upsert_message(c, &m, Container::Feed)?;
            }
            assert!(crate::db::trash::trash(c, 4)?);
            c.execute(
                "INSERT INTO sender_rules (pattern, action, target_container, created_at)
                 VALUES ('@Allowed.org', 'allow', 'feed', 0), ('x@blocked.org', 'block', 'feed', 0)",
                [],
            )?;
            let me = vec![" ME@gmail.com ".to_string()];
            let new = known_senders(c, &me)?;
            assert_eq!(new, old_known_senders(c, &me)?);
            assert_eq!(
                new,
                [
                    "@allowed.org",
                    "ann@x.com",
                    "bob@y.com",
                    "carl@z.com",
                    "eve@v.com"
                ]
            );
            assert_eq!(known_senders(c, &[])?, old_known_senders(c, &[])?);
            Ok(())
        })
        .unwrap();
    }
}
