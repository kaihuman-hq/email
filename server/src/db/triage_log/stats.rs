//! Per-key stats over `triage_log` (last [`WINDOW_DAYS`]), guards filled from stored data:
//! human (row flag), answered (`delete_log::wrote_to`), sensitive (category), has_rule (sender,
//! stack or smart rule for the key).

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension};

use super::super::DbResult;
use super::AUTOMATED_VIA;
use crate::proposals::SENSITIVE;
use crate::zero::suggest::{self, Stats};

/// Stats look back this many days.
pub const WINDOW_DAYS: i64 = 60;

struct Row {
    id: i64,
    at: i64,
    gm_thrid: i64,
    from: String,
    domain: String,
    group: Option<String>,
    list: Option<String>,
    action: String,
    container: String,
    opened: bool,
    age: i64,
    human: bool,
}

impl Row {
    fn keys(&self) -> Vec<String> {
        keys_of(
            &self.from,
            &self.domain,
            self.group.as_deref(),
            self.list.as_deref(),
        )
    }
}

/// Learning keys of one log row, most specific first; no domain key for free-mail.
pub fn keys_of(from: &str, domain: &str, group: Option<&str>, list: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(g) = group.filter(|g| !g.is_empty()) {
        out.push(format!("stack:{g}"));
    }
    out.push(format!("from:{from}"));
    if let Some(l) = list.filter(|l| !l.is_empty()) {
        out.push(format!("list:{l}"));
    }
    if !domain.is_empty() && !crate::db::categories::auto::is_free_mail(domain) {
        out.push(format!("domain:{domain}"));
    }
    out
}

#[derive(Default)]
struct Agg {
    s: Stats,
    ages: Vec<i64>,
    /// Newest sender first seen (rows come newest first).
    addrs: Vec<String>,
    threads: HashSet<i64>,
}

/// Stats for every key with rows in the window (no order).
pub fn stats(conn: &Connection, now: i64, me: &[String]) -> DbResult<Vec<Stats>> {
    Ok(collect(conn, now, me, None, None)?
        .into_iter()
        .map(|(s, _)| s)
        .collect())
}

/// Stats with the thread ids behind each key. `only` limits the keys, `exclude` leaves one
/// row out (the "without the last action" view of `zero::suggest::after_action`).
pub fn collect(
    conn: &Connection,
    now: i64,
    me: &[String],
    only: Option<&[String]>,
    exclude: Option<i64>,
) -> DbResult<Vec<(Stats, HashSet<i64>)>> {
    let marks = vec!["?"; AUTOMATED_VIA.len()].join(",");
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT id, at, gm_thrid, from_addr, domain, group_key, list_id, action, container,
                opened, age_secs, human
         FROM triage_log WHERE at >= ? AND via NOT IN ({marks})
         ORDER BY at DESC, id DESC"
    ))?;
    let mut p: Vec<rusqlite::types::Value> = vec![(now - WINDOW_DAYS * 86_400).into()];
    p.extend(AUTOMATED_VIA.iter().map(|v| v.to_string().into()));
    let rows = stmt
        .query_map(rusqlite::params_from_iter(p), |r| {
            Ok(Row {
                id: r.get(0)?,
                at: r.get(1)?,
                gm_thrid: r.get(2)?,
                from: r.get(3)?,
                domain: r.get(4)?,
                group: r.get(5)?,
                list: r.get(6)?,
                action: r.get(7)?,
                container: r.get(8)?,
                opened: r.get(9)?,
                age: r.get(10)?,
                human: r.get(11)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut aggs: HashMap<String, Agg> = HashMap::new();
    for row in rows.iter().filter(|r| Some(r.id) != exclude) {
        for k in row.keys() {
            if only.is_some_and(|o| !o.contains(&k)) {
                continue;
            }
            let a = aggs.entry(k.clone()).or_default();
            a.s.key = k;
            add(a, row);
        }
    }
    if aggs.is_empty() {
        return Ok(Vec::new());
    }
    let wrote = super::super::delete_log::wrote_to(conn, me)?;
    let all: Vec<&str> = aggs
        .values()
        .flat_map(|a| a.addrs.iter().map(String::as_str))
        .collect();
    let cats = super::super::categories::resolve_many(conn, &all)?;
    let smart = super::super::smart_rules::list(conn)?;
    let mut out = Vec::with_capacity(aggs.len());
    for (_, mut a) in aggs {
        a.ages.sort_unstable();
        a.s.delete_age_median = a.ages.get(a.ages.len() / 2).copied().unwrap_or(0);
        a.s.answered = a.addrs.iter().any(|x| wrote.contains(x));
        a.s.sensitive = a.addrs.iter().any(|x| {
            cats.get(x)
                .is_some_and(|c| SENSITIVE.contains(&c.category.id()))
        });
        a.s.has_rule = has_rule(conn, &a.s.key, &smart)?;
        a.s.name = name_of(conn, &a.s.key, a.addrs.first().map(String::as_str))?;
        out.push((a.s, a.threads));
    }
    Ok(out)
}

fn add(a: &mut Agg, r: &Row) {
    let s = &mut a.s;
    match r.action.as_str() {
        "delete" => {
            s.deleted += 1;
            if r.opened {
                a.ages.push(r.age);
            } else {
                s.deleted_unopened += 1;
            }
        }
        "done" => {
            s.done += 1;
            if !r.opened {
                s.done_unopened += 1;
            } else if r.container == "needs-answer" {
                s.done_from_needs += 1;
            }
        }
        "move:feed" => s.move_feed += 1,
        _ => return,
    }
    s.human |= r.human;
    s.first_at = if s.first_at == 0 {
        r.at
    } else {
        s.first_at.min(r.at)
    };
    s.last_at = s.last_at.max(r.at);
    if !a.addrs.contains(&r.from) {
        a.addrs.push(r.from.clone());
    }
    a.threads.insert(r.gm_thrid);
}

/// A sender / stack rule or a smart rule with the key's own condition exists.
pub(crate) fn has_rule(
    conn: &Connection,
    key: &str,
    smart: &[super::super::smart_rules::SmartRule],
) -> DbResult<bool> {
    let (kind, value) = key.split_once(':').unwrap_or(("", ""));
    let sender = match kind {
        "from" => super::super::rules::match_sender(conn, value)?.is_some(),
        "domain" => super::super::rules::match_sender(conn, &format!("@{value}"))?.is_some(),
        "stack" => super::super::smart_rules::find_stack_rule(conn, value)?.is_some(),
        _ => false,
    };
    if sender {
        return Ok(true);
    }
    let Some(want) = suggest::rule_condition(key) else {
        return Ok(false);
    };
    let same = |c: &crate::workflow::smart::Condition| {
        c.field == want.field
            && c.op == want.op
            && !c.negate
            && c.value.trim().eq_ignore_ascii_case(want.value.trim())
    };
    Ok(smart
        .iter()
        .any(|r| r.conditions.conditions.iter().any(same)))
}

/// Display name: the newest sender's name, else the domain's main label ("Stripe").
fn name_of(conn: &Connection, key: &str, addr: Option<&str>) -> DbResult<String> {
    let (kind, value) = key.split_once(':').unwrap_or(("", key));
    if kind == "domain" {
        return Ok(pretty_domain(value));
    }
    let Some(addr) = addr else {
        return Ok(value.to_string());
    };
    let name: Option<String> = conn
        .query_row(
            "SELECT name FROM sender_stats WHERE addr = ?1",
            [addr],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match name.map(|n| n.trim().to_string()) {
        Some(n) if !n.is_empty() => n,
        _ => pretty_domain(addr.rsplit_once('@').map_or(addr, |(_, d)| d)),
    })
}

/// `mail.stripe.com` -> `Stripe`.
pub(crate) fn pretty_domain(d: &str) -> String {
    let parts: Vec<&str> = d.split('.').filter(|p| !p.is_empty()).collect();
    let main = match parts.len() {
        0 => return d.to_string(),
        1 => parts[0],
        n => parts[n - 2],
    };
    let mut c = main.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => d.to_string(),
    }
}
