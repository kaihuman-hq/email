//! Sender categories (docs/plans/v14-b-sender-categories.md): ten fixed categories, manual
//! choices per address or `@domain` in `sender_categories`, auto categories computed on read
//! ([`auto::auto`]). Precedence: manual address > manual `@domain` (then parent domains) > auto.

pub mod auto;

use std::collections::HashMap;
use std::str::FromStr;

use rusqlite::{Connection, params, params_from_iter};

use super::{DbResult, now_unix};
pub use auto::{auto, is_free_mail};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Finance,
    Shopping,
    Travel,
    Dev,
    Social,
    News,
    Health,
    Civic,
    Personal,
    Other,
}

impl Category {
    /// In key order: `1`..`9`, then `0`.
    pub const ALL: [Category; 10] = [
        Category::Finance,
        Category::Shopping,
        Category::Travel,
        Category::Dev,
        Category::Social,
        Category::News,
        Category::Health,
        Category::Civic,
        Category::Personal,
        Category::Other,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Category::Finance => "finance",
            Category::Shopping => "shopping",
            Category::Travel => "travel",
            Category::Dev => "dev",
            Category::Social => "social",
            Category::News => "news",
            Category::Health => "health",
            Category::Civic => "civic",
            Category::Personal => "personal",
            Category::Other => "other",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Category::Finance => "Finance",
            Category::Shopping => "Shopping",
            Category::Travel => "Travel",
            Category::Dev => "Work & Dev",
            Category::Social => "Social",
            Category::News => "Newsletters",
            Category::Health => "Health",
            Category::Civic => "Gov & Utilities",
            Category::Personal => "Personal",
            Category::Other => "Other",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Category::Finance => "cat-finance",
            Category::Shopping => "cat-shopping",
            Category::Travel => "cat-travel",
            Category::Dev => "cat-dev",
            Category::Social => "cat-social",
            Category::News => "cat-news",
            Category::Health => "cat-health",
            Category::Civic => "cat-civic",
            Category::Personal => "cat-personal",
            Category::Other => "cat-other",
        }
    }

    /// Number key that sets this category in the view.
    pub fn key(self) -> char {
        match Self::ALL.iter().position(|c| *c == self) {
            Some(i) if i < 9 => char::from(b'1' + i as u8),
            _ => '0',
        }
    }
}

impl FromStr for Category {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let s = s.trim().to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|c| c.id() == s)
            .ok_or_else(|| format!("unknown category `{s}`"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Auto,
    Manual,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Auto => "auto",
            Source::Manual => "manual",
        }
    }

    /// Wording in titles and the view.
    pub fn label(self) -> &'static str {
        match self {
            Source::Auto => "auto",
            Source::Manual => "set by you",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SenderCategory {
    pub category: Category,
    pub source: Source,
}

/// Lowercased pattern: an address, or `@domain` (a bare domain gets the `@`). `None` if empty.
pub fn normalize_pattern(p: &str) -> Option<String> {
    let p = p.trim().to_ascii_lowercase();
    let p = if p.contains('@') { p } else { format!("@{p}") };
    (p.len() > 1 && !p.ends_with('@')).then_some(p)
}

/// Store a manual category for each pattern (replaces an earlier one).
pub fn set(conn: &Connection, patterns: &[String], cat: Category) -> DbResult<()> {
    let mut stmt = conn.prepare_cached(
        "INSERT INTO sender_categories (pattern, category, set_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(pattern) DO UPDATE SET category = excluded.category, set_at = excluded.set_at",
    )?;
    for p in patterns {
        stmt.execute(params![p, cat.id(), now_unix()])?;
    }
    Ok(())
}

/// Drop manual choices (back to auto). Returns how many existed.
pub fn clear(conn: &Connection, patterns: &[String]) -> DbResult<usize> {
    let mut stmt = conn.prepare_cached("DELETE FROM sender_categories WHERE pattern = ?1")?;
    let mut n = 0;
    for p in patterns {
        n += stmt.execute([p])?;
    }
    Ok(n)
}

/// All manual choices keyed by lowercased pattern.
pub fn manual_all(conn: &Connection) -> DbResult<HashMap<String, Category>> {
    let mut stmt = conn.prepare("SELECT lower(pattern), category FROM sender_categories")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = HashMap::new();
    for row in rows {
        let (p, c) = row?;
        if let Ok(c) = c.parse() {
            out.insert(p, c);
        }
    }
    Ok(out)
}

/// Manual category of an address: the address itself, then its domain and parent domains.
fn manual_for(manual: &HashMap<String, Category>, addr: &str) -> Option<Category> {
    if let Some(c) = manual.get(addr) {
        return Some(*c);
    }
    let mut domain = addr.rsplit_once('@')?.1;
    loop {
        if let Some(c) = manual.get(&format!("@{domain}")) {
            return Some(*c);
        }
        domain = domain.split_once('.')?.1;
        if !domain.contains('.') {
            return None;
        }
    }
}

fn resolve_one(
    manual: &HashMap<String, Category>,
    addr: &str,
    name: &str,
    bulk: bool,
) -> Option<SenderCategory> {
    if let Some(category) = manual_for(manual, addr) {
        return Some(SenderCategory {
            category,
            source: Source::Manual,
        });
    }
    auto(addr, name, bulk).map(|category| SenderCategory {
        category,
        source: Source::Auto,
    })
}

/// Lowercased, sorted, distinct, non-empty.
fn distinct(addrs: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = addrs
        .iter()
        .filter(|a| !a.is_empty())
        .map(|a| a.to_lowercase())
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Categories keyed by lowercased address (addresses without one are absent). The bulk flag
/// and display name come from `sender_stats` (primary key); senders whose every stored
/// message is in a trashed thread count as unknown (no name, not bulk). Name and bulk of
/// partly trashed senders include the trashed mail (`sender_stats` only grows them).
pub fn resolve_many(
    conn: &Connection,
    addrs: &[&str],
) -> DbResult<HashMap<String, SenderCategory>> {
    let distinct = distinct(addrs);
    let mut out = HashMap::new();
    if distinct.is_empty() {
        return Ok(out);
    }
    let manual = manual_all(conn)?;
    let marks = vec!["?"; distinct.len()].join(",");
    let mut stmt = conn.prepare(&format!(
        "SELECT addr, n, bulk, name FROM sender_stats WHERE addr IN ({marks})"
    ))?;
    let mut info: HashMap<String, (i64, bool, String)> = HashMap::new();
    for row in stmt.query_map(params_from_iter(&distinct), |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)? != 0,
            r.get::<_, String>(3)?,
        ))
    })? {
        let (a, n, bulk, name) = row?;
        info.insert(a, (n, bulk, name));
    }
    let found: Vec<String> = info.keys().cloned().collect();
    for (a, t) in super::sender_counts::trashed(conn, Some(&found))? {
        if info.get(&a).is_some_and(|i| i.0 - t <= 0) {
            info.remove(&a);
        }
    }
    for a in distinct {
        let (_, bulk, name) = info.remove(&a).unwrap_or_default();
        if let Some(sc) = resolve_one(&manual, &a, &name, bulk) {
            out.insert(a, sc);
        }
    }
    Ok(out)
}

/// One sender address in the categories view.
#[derive(Debug, Clone)]
pub struct SenderRow {
    pub addr: String,
    pub name: String,
    pub domain: String,
    pub count: i64,
    pub last_at: i64,
    pub current: Option<SenderCategory>,
    /// Auto category (also set when a manual one overrides it).
    pub suggestion: Option<Category>,
}

/// Counts for the filter bar (over all senders, ignoring the filter).
#[derive(Debug, Clone, Default)]
pub struct Counts {
    pub all: usize,
    /// No category at all.
    pub none: usize,
    /// Auto category only (not confirmed).
    pub auto: usize,
    pub by_category: HashMap<Category, usize>,
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// `""` all, `none`, `auto`, `manual` or a category id.
    pub cat: String,
    pub q: String,
}

pub struct SenderList {
    pub rows: Vec<SenderRow>,
    pub counts: Counts,
}

/// Every sender address (not mine) with count, last mail and resolved category, by address.
/// Reads `sender_stats`; count = stored messages minus those in trashed threads (senders at
/// 0 are left out). Name, bulk and last mail include trashed mail (`sender_stats` semantics).
fn all_senders(conn: &Connection, me: &[String]) -> DbResult<Vec<SenderRow>> {
    let manual = manual_all(conn)?;
    let trashed = super::sender_counts::trashed(conn, None)?;
    let mut stmt =
        conn.prepare_cached("SELECT addr, name, n, last_at, bulk FROM sender_stats ORDER BY addr")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)? != 0,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (addr, name, n, last_at, bulk) = row?;
        let count = n - trashed.get(&addr).copied().unwrap_or(0);
        if count <= 0 || me.iter().any(|m| m.eq_ignore_ascii_case(&addr)) {
            continue;
        }
        let domain = addr.rsplit_once('@').map(|x| x.1).unwrap_or("").to_string();
        out.push(SenderRow {
            current: resolve_one(&manual, &addr, &name, bulk),
            suggestion: auto(&addr, &name, bulk),
            addr,
            name,
            domain,
            count,
            last_at,
        });
    }
    Ok(out)
}

/// Senders for the view: filtered, uncategorized and auto-only first, then by count; at most
/// `limit` rows. `counts` covers all senders.
pub fn list_senders(
    conn: &Connection,
    me: &[String],
    f: &Filter,
    limit: usize,
) -> DbResult<SenderList> {
    Ok(list_senders_page(conn, me, f, 0, limit)?.0)
}

/// [`list_senders`] from `offset` (v23 S1: the view renders 100 at a time); `true` when more
/// rows follow the page.
pub fn list_senders_page(
    conn: &Connection,
    me: &[String],
    f: &Filter,
    offset: usize,
    limit: usize,
) -> DbResult<(SenderList, bool)> {
    let mut all = all_senders(conn, me)?;
    let mut counts = Counts {
        all: all.len(),
        ..Counts::default()
    };
    for r in &all {
        match r.current {
            None => counts.none += 1,
            Some(sc) => {
                if sc.source == Source::Auto {
                    counts.auto += 1;
                }
                *counts.by_category.entry(sc.category).or_default() += 1;
            }
        }
    }
    let q = f.q.trim().to_lowercase();
    all.retain(|r| {
        let cat_ok = match f.cat.as_str() {
            "" => true,
            "none" => r.current.is_none(),
            "auto" => r.current.is_some_and(|c| c.source == Source::Auto),
            "manual" => r.current.is_some_and(|c| c.source == Source::Manual),
            id => r.current.is_some_and(|c| c.category.id() == id),
        };
        cat_ok && (q.is_empty() || r.addr.contains(&q) || r.name.to_lowercase().contains(&q))
    });
    all.sort_by(|a, b| {
        // Uncategorized first, then auto suggestions, then the ones set by you.
        let rank = |r: &SenderRow| match r.current {
            None => 0,
            Some(c) if c.source == Source::Auto => 1,
            Some(_) => 2,
        };
        rank(a)
            .cmp(&rank(b))
            .then(b.count.cmp(&a.count))
            .then(a.addr.cmp(&b.addr))
    });
    let more = all.len() > offset + limit;
    let rows = all.into_iter().skip(offset).take(limit).collect();
    Ok((SenderList { rows, counts }, more))
}

/// Addresses whose category is `cat` (`None` = no category at all), for `category:` search.
pub fn addrs_in_category(
    conn: &Connection,
    me: &[String],
    cat: Option<Category>,
) -> DbResult<Vec<String>> {
    Ok(all_senders(conn, me)?
        .into_iter()
        .filter(|r| r.current.map(|c| c.category) == cat)
        .map(|r| r.addr)
        .collect())
}

#[cfg(test)]
const BULK: &str = "MAX(m.headers_json LIKE '%\"list-unsubscribe\"%')";

/// Pre-v20 reader (scan of `messages`), kept to check the new one against.
#[cfg(test)]
fn old_resolve_many(
    conn: &Connection,
    addrs: &[&str],
) -> DbResult<HashMap<String, SenderCategory>> {
    let mut distinct: Vec<String> = addrs
        .iter()
        .filter(|a| !a.is_empty())
        .map(|a| a.to_lowercase())
        .collect();
    distinct.sort();
    distinct.dedup();
    let mut out = HashMap::new();
    if distinct.is_empty() {
        return Ok(out);
    }
    let manual = manual_all(conn)?;
    let marks = vec!["?"; distinct.len()].join(",");
    let mut stmt = conn.prepare(&format!(
        "SELECT lower(m.from_addr), {BULK}, MAX(m.from_name) FROM messages m
         JOIN threads t ON t.gm_thrid = m.gm_thrid AND t.trashed_at IS NULL
         WHERE m.from_addr COLLATE NOCASE IN ({marks})
         GROUP BY m.from_addr COLLATE NOCASE"
    ))?;
    let mut info: HashMap<String, (bool, String)> = HashMap::new();
    for row in stmt.query_map(params_from_iter(&distinct), |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)? != 0,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (a, bulk, name) = row?;
        info.insert(a, (bulk, name));
    }
    for a in distinct {
        let (bulk, name) = info.remove(&a).unwrap_or_default();
        if let Some(sc) = resolve_one(&manual, &a, &name, bulk) {
            out.insert(a, sc);
        }
    }
    Ok(out)
}

/// Pre-v20 reader (scan of `messages`), kept to check the new one against.
#[cfg(test)]
fn old_all_senders(conn: &Connection, me: &[String]) -> DbResult<Vec<SenderRow>> {
    let manual = manual_all(conn)?;
    let mut stmt = conn.prepare(&format!(
        "SELECT lower(m.from_addr), MAX(m.from_name), COUNT(*), MAX(m.received_at), {BULK}
         FROM messages m JOIN threads t ON t.gm_thrid = m.gm_thrid AND t.trashed_at IS NULL
         WHERE m.from_addr != '' GROUP BY lower(m.from_addr)"
    ))?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)? != 0,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (addr, name, count, last_at, bulk) = row?;
        if me.iter().any(|m| m.eq_ignore_ascii_case(&addr)) {
            continue;
        }
        let domain = addr.rsplit_once('@').map(|x| x.1).unwrap_or("").to_string();
        out.push(SenderRow {
            current: resolve_one(&manual, &addr, &name, bulk),
            suggestion: auto(&addr, &name, bulk),
            addr,
            name,
            domain,
            count,
            last_at,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Container;
    use crate::db::Db;
    use crate::db::threads::{NewMessage, upsert_message};

    fn add(c: &mut Connection, id: i64, from: &str, headers: &str) {
        let m = NewMessage {
            gm_msgid: id,
            gm_thrid: id,
            imap_uid: id as u32,
            message_id_header: format!("<{id}@t>"),
            from_addr: from.into(),
            from_name: format!("N {from}"),
            subject: "s".into(),
            body_text: "b".into(),
            received_at: id,
            ..Default::default()
        };
        upsert_message(c, &m, Container::NeedsAnswer).unwrap();
        c.execute(
            "UPDATE messages SET headers_json = ?1 WHERE gm_msgid = ?2",
            params![headers, id],
        )
        .unwrap();
    }

    fn pat(p: &str) -> Vec<String> {
        vec![p.to_string()]
    }

    #[test]
    fn ids_keys_and_parse() {
        assert_eq!(Category::ALL.len(), 10);
        let keys: String = Category::ALL.iter().map(|c| c.key()).collect();
        assert_eq!(keys, "1234567890");
        for c in Category::ALL {
            assert_eq!(c.id().parse::<Category>().unwrap(), c);
            assert_eq!(c.icon(), format!("cat-{}", c.id()));
        }
        assert_eq!(Category::Dev.label(), "Work & Dev");
        assert!("nope".parse::<Category>().is_err());
    }

    #[test]
    fn normalize() {
        assert_eq!(
            normalize_pattern(" Ann@X.com ").as_deref(),
            Some("ann@x.com")
        );
        assert_eq!(normalize_pattern("X.com").as_deref(), Some("@x.com"));
        assert_eq!(normalize_pattern("@x.com").as_deref(), Some("@x.com"));
        assert_eq!(normalize_pattern("  "), None);
        assert_eq!(normalize_pattern("@"), None);
    }

    #[test]
    fn precedence_address_domain_parent_auto() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, "a@mail.acme.example", "{}");
            add(c, 2, "b@mail.acme.example", "{}");
            add(c, 3, "x@github.com", "{}");
            let get = |c: &Connection, a: &str| resolve_many(c, &[a]).unwrap().get(a).copied();
            assert_eq!(get(c, "x@github.com").unwrap().source, Source::Auto);
            assert_eq!(get(c, "a@mail.acme.example"), None);
            set(c, &pat("@acme.example"), Category::Shopping)?;
            let sc = get(c, "a@mail.acme.example").unwrap();
            assert_eq!(
                (sc.category, sc.source),
                (Category::Shopping, Source::Manual)
            );
            set(c, &pat("@mail.acme.example"), Category::Finance)?;
            assert_eq!(
                get(c, "a@mail.acme.example").unwrap().category,
                Category::Finance
            );
            set(
                c,
                &pat("A@mail.acme.example".to_lowercase().as_str()),
                Category::Other,
            )?;
            assert_eq!(
                get(c, "a@mail.acme.example").unwrap().category,
                Category::Other
            );
            assert_eq!(
                get(c, "b@mail.acme.example").unwrap().category,
                Category::Finance
            );
            // Manual beats auto.
            set(c, &pat("x@github.com"), Category::Personal)?;
            let sc = get(c, "x@github.com").unwrap();
            assert_eq!(
                (sc.category, sc.source),
                (Category::Personal, Source::Manual)
            );
            // Clear: back to auto.
            assert_eq!(clear(c, &pat("x@github.com"))?, 1);
            assert_eq!(get(c, "x@github.com").unwrap().category, Category::Dev);
            assert_eq!(clear(c, &pat("x@github.com"))?, 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn bulk_flag_makes_news() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(
                c,
                1,
                "hi@letters.example",
                r#"{"list-unsubscribe":"<mailto:u@x>"}"#,
            );
            add(c, 2, "hi@plain.example", "{}");
            let m = resolve_many(c, &["HI@letters.example", "hi@plain.example", ""])?;
            assert_eq!(m["hi@letters.example"].category, Category::News);
            assert!(!m.contains_key("hi@plain.example"));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn list_orders_filters_and_counts() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, "me@me.example", "{}");
            add(c, 2, "a@one.example", "{}");
            add(c, 3, "a@one.example", "{}");
            add(c, 4, "b@two.example", "{}");
            add(c, 5, "x@github.com", "{}");
            add(c, 6, "x@github.com", "{}");
            add(c, 7, "x@github.com", "{}");
            add(c, 8, "c@three.example", "{}");
            add(c, 9, "c@three.example", "{}");
            add(c, 10, "c@three.example", "{}");
            add(c, 11, "c@three.example", "{}");
            set(c, &pat("c@three.example"), Category::Health)?;
            let me = vec!["ME@me.example".to_string()];
            let l = list_senders(c, &me, &Filter::default(), 300)?;
            let order: Vec<&str> = l.rows.iter().map(|r| r.addr.as_str()).collect();
            // Uncategorized, then auto, then manual; each by count.
            assert_eq!(
                order,
                [
                    "a@one.example",
                    "b@two.example",
                    "x@github.com",
                    "c@three.example"
                ]
            );
            assert_eq!(l.counts.all, 4);
            assert_eq!(l.counts.none, 2);
            assert_eq!(l.counts.auto, 1);
            assert_eq!(l.counts.by_category[&Category::Health], 1);
            let f = |cat: &str, q: &str| Filter {
                cat: cat.into(),
                q: q.into(),
            };
            let n = |cat: &str, q: &str| list_senders(c, &me, &f(cat, q), 300).unwrap().rows.len();
            assert_eq!(n("none", ""), 2);
            assert_eq!(n("auto", ""), 1);
            assert_eq!(n("manual", ""), 1);
            assert_eq!(n("dev", ""), 1);
            assert_eq!(n("", "TWO"), 1);
            assert_eq!(list_senders(c, &me, &Filter::default(), 2)?.rows.len(), 2);
            let g = &l.rows[2];
            assert_eq!(g.domain, "github.com");
            assert_eq!(g.count, 3);
            assert_eq!(g.suggestion, Some(Category::Dev));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn addresses_by_category() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, "x@github.com", "{}");
            add(c, 2, "a@one.example", "{}");
            add(c, 3, "me@me.example", "{}");
            let me = vec!["me@me.example".to_string()];
            assert_eq!(
                addrs_in_category(c, &me, Some(Category::Dev))?,
                ["x@github.com"]
            );
            assert_eq!(addrs_in_category(c, &me, None)?, ["a@one.example"]);
            Ok(())
        })
        .unwrap();
    }
    /// Varied senders: case variants, bulk header, own mail, a fully and a partly trashed
    /// sender (the trashed mail is older, not bulk and carries a smaller name, so the
    /// documented `sender_stats` deviation does not show).
    fn seed_varied(c: &mut Connection) {
        let rows: [(i64, i64, &str, &str, bool); 11] = [
            (1, 1, "Ann@One.example", "Ann", false),
            (2, 2, "ann@one.example", "Ann B", false),
            (3, 3, "news@letters.example", "News", true),
            (4, 3, "News@Letters.example", "News Team", false),
            (5, 4, "me@me.example", "Me", false),
            (6, 5, "x@github.com", "GitHub", false),
            (7, 6, "gone@away.example", "Gone", true),
            (8, 7, "part@two.example", "A", false),
            (9, 8, "part@two.example", "Part", false),
            (10, 9, "", "", false),
            (11, 10, "acct@bank.example", "Bank alerts", false),
        ];
        for (id, thr, from, name, bulk) in rows {
            let mut headers = crate::workflow::Headers::default();
            if bulk {
                headers.insert("list-unsubscribe".into(), "<mailto:u@x>".into());
            }
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: thr,
                imap_uid: id as u32,
                message_id_header: format!("<{id}@t>"),
                from_addr: from.into(),
                from_name: name.into(),
                to_addrs: vec!["Me <me@me.example>".into(), "Zed <zed@z.example>".into()],
                subject: "s".into(),
                body_text: "b".into(),
                received_at: 100 + id,
                headers,
                ..Default::default()
            };
            upsert_message(c, &m, Container::NeedsAnswer).unwrap();
        }
        assert!(crate::db::trash::trash(c, 6).unwrap());
        assert!(crate::db::trash::trash(c, 7).unwrap());
    }

    type Row = (
        String,
        String,
        String,
        i64,
        i64,
        Option<(Category, &'static str)>,
        Option<Category>,
    );

    fn rows(v: Vec<SenderRow>) -> Vec<Row> {
        v.into_iter()
            .map(|r| {
                (
                    r.addr,
                    r.name,
                    r.domain,
                    r.count,
                    r.last_at,
                    r.current.map(|c| (c.category, c.source.as_str())),
                    r.suggestion,
                )
            })
            .collect()
    }

    #[test]
    fn readers_match_the_old_scans() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            seed_varied(c);
            set(c, &pat("@bank.example"), Category::Finance)?;
            let me = vec!["ME@me.example".to_string()];
            let new = rows(all_senders(c, &me)?);
            assert_eq!(new, rows(old_all_senders(c, &me)?));
            let addrs: Vec<&str> = new.iter().map(|r| r.0.as_str()).collect();
            assert_eq!(
                addrs,
                [
                    "acct@bank.example",
                    "ann@one.example",
                    "news@letters.example",
                    "part@two.example",
                    "x@github.com"
                ],
                "own, empty and fully trashed senders left out; by address"
            );
            assert_eq!(new[3].3, 1, "trashed mail does not count");
            let q = [
                "ANN@one.example",
                "news@LETTERS.example",
                "gone@away.example",
                "part@two.example",
                "x@github.com",
                "acct@bank.example",
                "none@nowhere.example",
                "",
            ];
            let get = |m: HashMap<String, SenderCategory>| {
                let mut v: Vec<_> = m
                    .into_iter()
                    .map(|(a, sc)| (a, sc.category, sc.source.as_str()))
                    .collect();
                v.sort();
                v
            };
            assert_eq!(get(resolve_many(c, &q)?), get(old_resolve_many(c, &q)?));
            for cat in [None, Some(Category::News), Some(Category::Dev)] {
                assert_eq!(
                    addrs_in_category(c, &me, cat)?,
                    old_all_senders(c, &me)?
                        .into_iter()
                        .filter(|r| r.current.map(|c| c.category) == cat)
                        .map(|r| r.addr)
                        .collect::<Vec<_>>()
                );
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn sender_stats_bulk_includes_trashed_mail() {
        // Documented deviation: a partly trashed sender keeps the bulk flag of its trashed
        // mail (the old scan dropped it).
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, "hi@letters.example", "{}");
            add(
                c,
                2,
                "hi@letters.example",
                r#"{"list-unsubscribe":"<mailto:u@x>"}"#,
            );
            assert!(crate::db::trash::trash(c, 2)?);
            let a = ["hi@letters.example"];
            assert!(old_resolve_many(c, &a)?.is_empty());
            assert_eq!(resolve_many(c, &a)?[a[0]].category, Category::News);
            Ok(())
        })
        .unwrap();
    }
}
