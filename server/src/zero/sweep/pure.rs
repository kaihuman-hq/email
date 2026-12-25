//! Pure Sweep assembly: candidate threads in, batches out (sources in plan order, a thread in
//! at most one batch, people only in the stale To do batch). Rule hints are added by `build`.

use std::collections::{HashMap, HashSet};

use super::{Act, Action, Avatar, Batch, Sample, Source};
use crate::workflow::notice::{Kind, ci_ok};

const DAY: i64 = 86_400;
/// A to-do older than this is stale.
pub const TODO_STALE: i64 = 14 * DAY;
/// Unread Feed / Records mail older than this is "the rest".
pub const REST_AFTER: i64 = 3 * DAY;
/// "0 opened in 30 days" window of the unsubscribe default.
pub const UNSUB_WINDOW: i64 = 30 * DAY;
/// Snooze alternative of the stale To do batch.
pub const SNOOZE_FOR: i64 = 7 * DAY;

/// One candidate thread (live, not set aside, not snoozed).
#[derive(Debug, Clone, Default)]
pub struct Th {
    pub id: i64,
    pub container: String,
    /// Subject of the newest message not mine (else the thread's).
    pub subject: String,
    pub at: i64,
    pub unread: i64,
    pub group: Option<String>,
    pub group_title: Option<String>,
    pub kind: Option<Kind>,
    /// Newest sender not mine, lowercase ("" when every message is mine).
    pub from: String,
    pub name: String,
    /// Notice kind, automated sender or bulk mail (people: false).
    pub automated: bool,
    /// `List-Unsubscribe` on the newest foreign message.
    pub unsub: bool,
    pub todo: bool,
}

/// Newest live thread of a stack (any container): what "superseded" compares against.
#[derive(Debug, Clone)]
pub struct Newest {
    pub id: i64,
    pub at: i64,
    pub kind: Option<Kind>,
    pub subject: String,
}

/// What the assembly needs besides the threads.
#[derive(Debug, Default)]
pub struct Ctx {
    pub now: i64,
    /// Addresses I wrote to (answered senders).
    pub wrote: HashSet<String>,
    /// Threads with a v16 delete proposal.
    pub proposed: HashSet<i64>,
    /// Newest thread per stack key.
    pub newest: HashMap<String, Newest>,
    /// Threads a Sweep act moved recently: in no batch (else a notice moved to Feed comes
    /// back as a feed batch on the next load).
    pub swept: HashSet<i64>,
}

/// Life of a notice kind (code 1 day, review 7 days, shipping / order 30 days, others none).
pub fn life(k: Kind) -> Option<i64> {
    match k {
        Kind::Code => Some(DAY),
        Kind::Review => Some(7 * DAY),
        Kind::Shipping | Kind::Order => Some(30 * DAY),
        _ => None,
    }
}

/// A shipping subject that says the parcel arrived ("not delivered" does not count).
pub fn delivered(subject: &str) -> bool {
    let s = subject.to_lowercase();
    let neg = [
        "undeliver",
        "not delivered",
        "nicht zugestellt",
        "could not be delivered",
    ];
    if neg.iter().any(|n| s.contains(n)) {
        return false;
    }
    ["delivered", "zugestellt", "geliefert", "angekommen"]
        .iter()
        .any(|w| s.contains(w))
}

fn open_box(c: &str) -> bool {
    matches!(c, "needs-answer" | "feed" | "paper-trail")
}

fn feedish(c: &str) -> bool {
    matches!(c, "feed" | "paper-trail")
}

/// `1 day`, `N days`.
pub fn days_word(d: i64) -> String {
    if d == 1 {
        "1 day".into()
    } else {
        format!("{d} days")
    }
}

/// "4 of 5 unopened · last 14 days" (days since the oldest thread, at least 1).
pub fn why_unopened(unread: i64, count: i64, oldest: i64, now: i64) -> String {
    let d = ((now - oldest).max(0) + DAY - 1) / DAY;
    format!(
        "{unread} of {count} unopened · last {}",
        days_word(d.max(1))
    )
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The stack / sender key of a thread (`stack:<g>` or `from:<addr>`).
pub fn key_of(t: &Th) -> String {
    match t.group.as_deref().filter(|g| !g.is_empty()) {
        Some(g) => format!("stack:{g}"),
        None => format!("from:{}", t.from),
    }
}

fn act(a: Action) -> Act {
    Act::new(a)
}

fn mv(to: &str) -> Act {
    Act {
        to: Some(to.into()),
        ..Act::new(Action::Move)
    }
}

fn after(days: i64) -> Act {
    Act {
        days: Some(days),
        ..Act::new(Action::DeleteAfter)
    }
}

/// Title of a keyed batch: stack title, sender name, else the sender's domain.
fn title_of(t: &Th) -> String {
    if let Some(g) = t.group_title.as_deref().filter(|g| !g.trim().is_empty())
        && t.group.is_some()
    {
        return g.trim().to_string();
    }
    if !t.name.trim().is_empty() {
        return t.name.trim().to_string();
    }
    crate::db::triage_log::pretty_domain(t.from.rsplit_once('@').map_or(&t.from, |(_, d)| d))
}

/// A batch over `ts` (any order; sorted newest first here).
fn batch(id: String, source: Source, title: String, why: String, mut ts: Vec<&Th>) -> Batch {
    ts.sort_by(|a, b| b.at.cmp(&a.at).then(b.id.cmp(&a.id)));
    Batch {
        id,
        source,
        title,
        count: ts.len() as i64,
        unread: ts.iter().filter(|t| t.unread > 0).count() as i64,
        why,
        ids: ts.iter().map(|t| t.id.to_string()).collect(),
        sample: ts
            .iter()
            .take(3)
            .map(|t| Sample {
                id: t.id.to_string(),
                subject: t.subject.clone(),
                at: t.at,
            })
            .collect(),
        avatar: None,
        suggest: act(Action::Done),
        alts: Vec::new(),
        rule: None,
    }
}

/// Group `ts` by `f` keeping first-seen order of keys.
fn group_by<'a>(ts: &[&'a Th], f: impl Fn(&Th) -> String) -> Vec<(String, Vec<&'a Th>)> {
    let mut out: Vec<(String, Vec<&Th>)> = Vec::new();
    for t in ts {
        let k = f(t);
        match out.iter_mut().find(|(x, _)| *x == k) {
            Some((_, v)) => v.push(t),
            None => out.push((k, vec![t])),
        }
    }
    out
}

/// Superseded by a newer resolved thread of its stack (ci ok, or a delivered shipping).
fn superseded(t: &Th, cx: &Ctx) -> bool {
    let (Some(g), Some(k)) = (t.group.as_deref(), t.kind) else {
        return false;
    };
    let Some(n) = cx.newest.get(g) else {
        return false;
    };
    if n.id == t.id || n.at < t.at {
        return false;
    }
    match n.kind {
        Some(Kind::Ci) => k == Kind::Ci && ci_ok(&n.subject) == Some(true),
        Some(Kind::Shipping) => matches!(k, Kind::Shipping | Kind::Order) && delivered(&n.subject),
        _ => false,
    }
}

/// Every batch, sources in plan order, then count desc (ties: id).
pub fn assemble(ths: &[Th], cx: &Ctx) -> Vec<Batch> {
    let now = cx.now;
    let mut taken: HashSet<i64> = HashSet::new();
    let mut out: Vec<Batch> = Vec::new();
    let src = |out: &mut Vec<Batch>, taken: &mut HashSet<i64>, mut bs: Vec<Batch>| {
        bs.sort_by(|a, b| b.count.cmp(&a.count).then(a.id.cmp(&b.id)));
        for b in &bs {
            taken.extend(b.ids.iter().filter_map(|i| i.parse::<i64>().ok()));
        }
        out.extend(bs);
    };
    let free = |taken: &HashSet<i64>, p: &dyn Fn(&Th) -> bool| -> Vec<&Th> {
        ths.iter()
            .filter(|t| !taken.contains(&t.id) && !cx.swept.contains(&t.id) && p(t))
            .collect()
    };

    // 1. expired
    let exp = free(&taken, &|t| {
        t.automated
            && open_box(&t.container)
            && t.kind.and_then(life).is_some_and(|l| now - t.at > l)
    });
    let mut bs = Vec::new();
    for (k, ts) in group_by(&exp, |t| t.kind.map_or("", Kind::as_str).to_string()) {
        let kind = Kind::parse(&k).unwrap_or(Kind::Code);
        let (title, what) = match kind {
            Kind::Code => ("Old sign-in codes", ("code", "codes")),
            Kind::Shipping => (
                "Old shipping updates",
                ("shipping update", "shipping updates"),
            ),
            _ => ("Old order mails", ("order mail", "order mails")),
        };
        let why = format!(
            "{} older than {}",
            plural(ts.len(), what.0, what.1),
            days_word(life(kind).unwrap_or(DAY) / DAY)
        );
        let mut b = batch(
            format!("expired:{k}"),
            Source::Expired,
            title.into(),
            why,
            ts,
        );
        b.suggest = act(Action::Delete);
        b.alts = vec![act(Action::Done)];
        bs.push(b);
    }
    src(&mut out, &mut taken, bs);

    // 2. superseded
    let sup = free(&taken, &|t| {
        t.automated && open_box(&t.container) && superseded(t, cx)
    });
    let mut bs = Vec::new();
    for (g, mut ts) in group_by(&sup, |t| t.group.clone().unwrap_or_default()) {
        let ci = cx.newest.get(&g).and_then(|n| n.kind) == Some(Kind::Ci);
        let title = title_of(ts[0]);
        let why = if ci {
            format!(
                "{} · the newest passed",
                plural(ts.len(), "older run", "older runs")
            )
        } else {
            format!(
                "{} · delivered since",
                plural(ts.len(), "older update", "older updates")
            )
        };
        // The resolving mail itself (passed run, "delivered") needs no answer either: one batch.
        if let Some(n) = cx.newest.get(&g)
            && let Some(t) = ths.iter().find(|t| {
                t.id == n.id
                    && !taken.contains(&t.id)
                    && !cx.swept.contains(&t.id)
                    && t.automated
                    && open_box(&t.container)
            })
        {
            ts.push(t);
        }
        let mut b = batch(
            format!("superseded:{g}"),
            Source::Superseded,
            title,
            why,
            ts,
        );
        b.alts = vec![act(Action::Delete)];
        bs.push(b);
    }
    src(&mut out, &mut taken, bs);

    // 3. proposed
    let pro = free(&taken, &|t| {
        t.automated && open_box(&t.container) && cx.proposed.contains(&t.id)
    });
    if !pro.is_empty() {
        let why = format!(
            "{} like mail you delete unopened",
            plural(pro.len(), "mail", "mails")
        );
        let mut b = batch(
            "proposed".into(),
            Source::Proposed,
            "Mail you usually delete".into(),
            why,
            pro,
        );
        b.suggest = act(Action::Delete);
        b.alts = vec![act(Action::Done)];
        src(&mut out, &mut taken, vec![b]);
    }

    // 4. notice
    let not = free(&taken, &|t| t.automated && t.container == "needs-answer");
    let mut bs = Vec::new();
    for (k, ts) in group_by(&not, key_of) {
        let answered = ts.iter().any(|t| cx.wrote.contains(&t.from));
        let mut b = keyed(format!("notice:{k}"), Source::Notice, ts, now);
        if answered {
            b.alts = vec![mv("feed"), act(Action::Delete), after(7)];
        } else {
            b.suggest = mv("feed");
            b.alts = vec![act(Action::Done), act(Action::Delete), after(7)];
        }
        bs.push(b);
    }
    src(&mut out, &mut taken, bs);

    // 5. feed
    let fd = free(&taken, &|t| t.automated && feedish(&t.container));
    let mut bs = Vec::new();
    for (k, ts) in group_by(&fd, key_of) {
        if ts.len() < 2 {
            continue;
        }
        let unsub = ts.iter().any(|t| t.unsub);
        let opened = ts
            .iter()
            .any(|t| t.unread == 0 && now - t.at <= UNSUB_WINDOW);
        let mut b = keyed(format!("feed:{k}"), Source::Feed, ts, now);
        if unsub && !opened {
            b.suggest = act(Action::UnsubDelete);
            b.alts = vec![act(Action::Done), act(Action::Delete)];
        } else {
            b.alts = vec![act(Action::Delete), after(7)];
            if unsub {
                b.alts.push(act(Action::UnsubDelete));
            }
        }
        bs.push(b);
    }
    src(&mut out, &mut taken, bs);

    // 6. todo:stale (people too)
    let td = free(&taken, &|t| t.todo && now - t.at > TODO_STALE);
    if !td.is_empty() {
        let why = format!(
            "{} older than {}",
            plural(td.len(), "to-do", "to-dos"),
            days_word(TODO_STALE / DAY)
        );
        let mut b = batch(
            "todo:stale".into(),
            Source::Todo,
            "Old to-dos".into(),
            why,
            td,
        );
        b.suggest = act(Action::Keep);
        b.alts = vec![
            act(Action::Done),
            Act {
                until: Some(now + SNOOZE_FOR),
                ..Act::new(Action::Snooze)
            },
        ];
        src(&mut out, &mut taken, vec![b]);
    }

    // 7. rest
    let rest = free(&taken, &|t| {
        t.automated && feedish(&t.container) && t.unread > 0 && now - t.at > REST_AFTER
    });
    if !rest.is_empty() {
        let why = format!(
            "{} older than {}",
            plural(rest.len(), "unread mail", "unread mails"),
            days_word(REST_AFTER / DAY)
        );
        let mut b = batch(
            "rest".into(),
            Source::Rest,
            "Older unread in Feed and Records".into(),
            why,
            rest,
        );
        b.alts = vec![act(Action::Delete)];
        src(&mut out, &mut taken, vec![b]);
    }
    out
}

/// A notice / feed batch: title and avatar from the newest thread, "N of M unopened" reason.
fn keyed(id: String, source: Source, ts: Vec<&Th>, now: i64) -> Batch {
    let newest = ts
        .iter()
        .max_by(|a, b| a.at.cmp(&b.at).then(a.id.cmp(&b.id)))
        .copied()
        .unwrap_or(ts[0]);
    let title = title_of(newest);
    let oldest = ts.iter().map(|t| t.at).min().unwrap_or(now);
    let unread = ts.iter().filter(|t| t.unread > 0).count() as i64;
    let why = why_unopened(unread, ts.len() as i64, oldest, now);
    let avatar = Avatar {
        addr: newest.from.clone(),
        name: title.clone(),
    };
    let mut b = batch(id, source, title, why, ts);
    b.avatar = Some(avatar);
    b
}

#[cfg(test)]
#[path = "pure_tests.rs"]
mod tests;
