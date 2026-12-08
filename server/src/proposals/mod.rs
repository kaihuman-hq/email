//! Delete proposals (v16 WP-B), pure: which deleted-before keys a thread has, the hard
//! exclusions, and the score. Storage is `db::delete_log`; design: `docs/plans/v16-r2.md`.
//! Nothing here deletes: a proposal is only a suggestion the owner confirms.

use std::collections::HashMap;

/// Kind of a learning key (most specific first).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyKind {
    Stack,
    From,
    List,
    Domain,
}

impl KeyKind {
    pub fn as_str(self) -> &'static str {
        match self {
            KeyKind::Stack => "stack",
            KeyKind::From => "from",
            KeyKind::List => "list",
            KeyKind::Domain => "domain",
        }
    }

    pub fn parse(s: &str) -> Option<KeyKind> {
        Some(match s {
            "stack" => KeyKind::Stack,
            "from" => KeyKind::From,
            "list" => KeyKind::List,
            "domain" => KeyKind::Domain,
            _ => return None,
        })
    }

    /// Evidence needed before a key is used (`du + do + kr`).
    fn min_total(self) -> i64 {
        if self == KeyKind::Domain { 10 } else { 5 }
    }

    /// Word for the evidence chip.
    pub fn label(self) -> &'static str {
        match self {
            KeyKind::Stack => "stack",
            KeyKind::From => "sender",
            KeyKind::List => "list",
            KeyKind::Domain => "domain",
        }
    }
}

/// `kind:value`, e.g. `from:news@shop.example`.
pub fn key(kind: KeyKind, value: &str) -> String {
    format!("{}:{}", kind.as_str(), value)
}

/// Kind of a stored key (`None` for a thread verdict `thread:<id>` or garbage).
pub fn key_kind(key: &str) -> Option<KeyKind> {
    key.split_once(':').and_then(|(k, _)| KeyKind::parse(k))
}

/// Category ids (`db::categories::Category::id`) with a stricter bar.
pub const SENSITIVE: &[&str] = &["finance", "health", "civic", "personal"];
/// Category ids that earn a bonus.
const BONUS_CATS: &[&str] = &["news", "shopping", "social"];
/// Unread for this long in Feed / Records = ignored.
pub const IGNORED_AFTER: i64 = 14 * 86_400;
/// A key whose last delete is older than this proposes nothing.
pub const STALE_AFTER: i64 = 90 * 86_400;
/// First Keep on a key silences it this long; a second Keep for good.
pub const KEEP_OFF: i64 = 30 * 86_400;

/// What the rules look at for one thread (built by `db::delete_log::facts`).
#[derive(Debug, Clone, Default)]
pub struct ThreadFacts {
    pub gm_thrid: i64,
    pub container: String,
    /// Newest foreign sender, lowercase.
    pub from_addr: String,
    pub group_key: Option<String>,
    pub list_id: Option<String>,
    pub category: Option<String>,
    /// No unread message.
    pub read: bool,
    /// Any message of the thread is mine.
    pub any_mine: bool,
    /// I have written to `from_addr` before.
    pub wrote_to_sender: bool,
    /// Sender is automated (noreply, Auto-Submitted).
    pub automated: bool,
    /// Has `List-Unsubscribe`.
    pub unsub: bool,
    pub needs_action: bool,
    pub pinned: bool,
    pub snoozed: bool,
    pub reminder: bool,
    pub todo: bool,
    pub dev: bool,
    pub user_label: bool,
    pub ics: bool,
    pub attachment: bool,
    /// A sender / stack rule sends this mail to Needs answer.
    pub rule_needs_answer: bool,
    /// A smart rule sets needs action on it.
    pub smart_needs_action: bool,
}

impl ThreadFacts {
    pub fn domain(&self) -> Option<&str> {
        self.from_addr
            .rsplit_once('@')
            .map(|(_, d)| d)
            .filter(|d| !d.is_empty())
    }

    fn human(&self) -> bool {
        !self.automated && !self.unsub
    }
}

/// Why a thread is never proposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Container,
    Mine,
    WroteTo,
    Human,
    Read,
    NeedsAction,
    Pinned,
    Snoozed,
    Reminder,
    Todo,
    Dev,
    Label,
    Invite,
    Attachment,
    Rule,
    NoSender,
}

/// Containers that may hold proposals.
pub const CONTAINERS: &[&str] = &["needs-answer", "waiting", "feed", "paper-trail"];

/// Hard exclusions, in a fixed order (first hit wins).
pub fn excluded(f: &ThreadFacts) -> Option<Reason> {
    let checks = [
        (
            !CONTAINERS.contains(&f.container.as_str()),
            Reason::Container,
        ),
        (f.from_addr.is_empty(), Reason::NoSender),
        (f.any_mine, Reason::Mine),
        (f.wrote_to_sender, Reason::WroteTo),
        (f.human() && f.container == "needs-answer", Reason::Human),
        (f.read, Reason::Read),
        (f.needs_action, Reason::NeedsAction),
        (f.pinned, Reason::Pinned),
        (f.snoozed, Reason::Snoozed),
        (f.reminder, Reason::Reminder),
        (f.todo, Reason::Todo),
        (f.dev, Reason::Dev),
        (f.user_label, Reason::Label),
        (f.ics, Reason::Invite),
        (f.attachment, Reason::Attachment),
        (f.rule_needs_answer || f.smart_needs_action, Reason::Rule),
    ];
    checks.into_iter().find(|(hit, _)| *hit).map(|(_, r)| r)
}

/// The thread's learning keys, most specific first. No domain key for free-mail.
pub fn keys(f: &ThreadFacts) -> Vec<(KeyKind, String)> {
    let mut out = Vec::new();
    if let Some(g) = f.group_key.as_deref().filter(|g| !g.is_empty()) {
        out.push((KeyKind::Stack, key(KeyKind::Stack, g)));
    }
    if !f.from_addr.is_empty() {
        out.push((KeyKind::From, key(KeyKind::From, &f.from_addr)));
    }
    if let Some(l) = f.list_id.as_deref().filter(|l| !l.is_empty()) {
        out.push((KeyKind::List, key(KeyKind::List, l)));
    }
    if let Some(d) = f
        .domain()
        .filter(|d| !crate::db::categories::auto::is_free_mail(d))
    {
        out.push((KeyKind::Domain, key(KeyKind::Domain, d)));
    }
    out
}

/// Evidence for one key.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KeyStats {
    /// Deleted unopened.
    pub du: i64,
    /// Deleted opened.
    pub dopen: i64,
    /// Kept and read (still stored).
    pub kr: i64,
    /// Kept, unread for over [`IGNORED_AFTER`] in Feed / Records.
    pub ig: i64,
    /// Newest delete (unix seconds), 0 = none.
    pub last_delete: i64,
}

impl KeyStats {
    pub fn total(&self) -> i64 {
        self.du + self.dopen + self.kr
    }

    /// `(du + 0.5 ig) / (du + do + kr + 0.5 ig + 2)`.
    pub fn p(&self) -> f64 {
        let ig = 0.5 * self.ig as f64;
        (self.du as f64 + ig) / (self.total() as f64 + ig + 2.0)
    }
}

/// A key verdict (`proposal_verdict`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    pub keeps: i64,
    pub at: i64,
}

impl Verdict {
    /// True while the verdict silences proposals.
    pub fn silences(&self, now: i64) -> bool {
        self.keeps >= 2 || (self.keeps >= 1 && now - self.at < KEEP_OFF)
    }
}

/// A proposal for one thread.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub gm_thrid: i64,
    pub kind: KeyKind,
    pub key: String,
    pub p: f64,
    pub du: i64,
    pub total: i64,
}

impl Proposal {
    /// "9 of 10 deleted unopened · sender".
    pub fn evidence(&self) -> String {
        format!(
            "{} of {} deleted unopened · {}",
            self.du,
            self.total,
            self.kind.label()
        )
    }
}

/// Score a thread. `stats` and `verdicts` are keyed by full key (`from:a@b`); the thread
/// verdict is `thread:<id>`. `None` = no proposal.
pub fn score(
    f: &ThreadFacts,
    stats: &HashMap<String, KeyStats>,
    verdicts: &HashMap<String, Verdict>,
    now: i64,
) -> Option<Proposal> {
    if excluded(f).is_some() {
        return None;
    }
    if verdicts.contains_key(&format!("thread:{}", f.gm_thrid)) {
        return None;
    }
    let ks = keys(f);
    if ks
        .iter()
        .any(|(_, k)| verdicts.get(k).is_some_and(|v| v.silences(now)))
    {
        return None;
    }
    let (kind, k, st) = ks.into_iter().find_map(|(kind, k)| {
        let st = stats.get(&k).copied().unwrap_or_default();
        (st.total() >= kind.min_total()).then_some((kind, k, st))
    })?;
    if now - st.last_delete > STALE_AFTER {
        return None;
    }
    let cat = f.category.as_deref().unwrap_or("");
    let mut bonus = 0.0;
    if f.unsub || f.automated {
        bonus += 0.05;
    }
    if BONUS_CATS.contains(&cat) {
        bonus += 0.05;
    }
    let p = st.p() + bonus;
    let (bar, min_du) = if SENSITIVE.contains(&cat) {
        (0.92, 8)
    } else {
        (0.80, 4)
    };
    (p >= bar - 1e-9 && st.du >= min_du).then(|| Proposal {
        gm_thrid: f.gm_thrid,
        kind,
        key: k,
        p,
        du: st.du,
        total: st.total(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn news() -> ThreadFacts {
        ThreadFacts {
            gm_thrid: 7,
            container: "feed".into(),
            from_addr: "news@shop.example".into(),
            unsub: true,
            ..Default::default()
        }
    }

    fn st(du: i64, dopen: i64, kr: i64, ig: i64) -> KeyStats {
        KeyStats {
            du,
            dopen,
            kr,
            ig,
            last_delete: NOW - 86_400,
        }
    }

    fn one(k: &str, s: KeyStats) -> HashMap<String, KeyStats> {
        HashMap::from([(k.to_string(), s)])
    }

    #[test]
    fn keys_most_specific_first_and_no_freemail_domain() {
        let mut f = news();
        f.group_key = Some("domain:shop.example".into());
        f.list_id = Some("deals.shop.example".into());
        let k: Vec<String> = keys(&f).into_iter().map(|x| x.1).collect();
        assert_eq!(
            k,
            [
                "stack:domain:shop.example",
                "from:news@shop.example",
                "list:deals.shop.example",
                "domain:shop.example"
            ]
        );
        f.from_addr = "pal@gmail.com".into();
        f.group_key = None;
        f.list_id = None;
        assert_eq!(keys(&f).len(), 1);
    }

    #[test]
    fn thresholds() {
        let f = news();
        let none = HashMap::new();
        // 5 unopened deletes: p = 5/7 + 0.05 (unsub) = 0.764 < 0.80.
        assert!(
            score(
                &f,
                &one("from:news@shop.example", st(5, 0, 0, 0)),
                &none,
                NOW
            )
            .is_none()
        );
        // 6: 6/8 + 0.05 = 0.80.
        let p = score(
            &f,
            &one("from:news@shop.example", st(6, 0, 0, 0)),
            &none,
            NOW,
        )
        .unwrap();
        assert_eq!(p.kind, KeyKind::From);
        assert_eq!(p.evidence(), "6 of 6 deleted unopened · sender");
        // Shopping adds another 0.05: 5 deletes are enough.
        let mut g = news();
        g.category = Some("shopping".into());
        assert!(
            score(
                &g,
                &one("from:news@shop.example", st(5, 0, 0, 0)),
                &none,
                NOW
            )
            .is_some()
        );
        // du >= 4 even when p is high.
        let mut few = news();
        few.category = Some("shopping".into());
        assert!(
            score(
                &few,
                &one("from:news@shop.example", st(3, 2, 0, 20)),
                &none,
                NOW
            )
            .is_none()
        );
        assert!(
            score(
                &few,
                &one("from:news@shop.example", st(4, 1, 0, 8)),
                &none,
                NOW
            )
            .is_some()
        );
        // Opened deletes and kept-read mail pull p down.
        assert!(
            score(
                &f,
                &one("from:news@shop.example", st(8, 2, 2, 0)),
                &none,
                NOW
            )
            .is_none()
        );
        // Below the evidence minimum the key is not used at all.
        assert!(
            score(
                &f,
                &one("from:news@shop.example", st(4, 0, 0, 20)),
                &none,
                NOW
            )
            .is_none()
        );
    }

    #[test]
    fn first_key_with_enough_evidence_wins() {
        let mut f = news();
        f.group_key = Some("tpl:x".into());
        let stats = HashMap::from([
            ("stack:tpl:x".to_string(), st(2, 0, 0, 0)),
            ("from:news@shop.example".to_string(), st(9, 0, 0, 0)),
        ]);
        let p = score(&f, &stats, &HashMap::new(), NOW).unwrap();
        assert_eq!(p.key, "from:news@shop.example");
        // A stack with enough evidence that says keep wins over a deleting sender.
        let stats = HashMap::from([
            ("stack:tpl:x".to_string(), st(1, 2, 5, 0)),
            ("from:news@shop.example".to_string(), st(9, 0, 0, 0)),
        ]);
        assert!(score(&f, &stats, &HashMap::new(), NOW).is_none());
        // Domain needs 10.
        let mut d = news();
        d.from_addr = "x@shop.example".into();
        let s9 = one("domain:shop.example", st(9, 0, 0, 0));
        assert!(score(&d, &s9, &HashMap::new(), NOW).is_none());
        let s10 = one("domain:shop.example", st(10, 0, 0, 0));
        assert_eq!(
            score(&d, &s10, &HashMap::new(), NOW).unwrap().kind,
            KeyKind::Domain
        );
    }

    #[test]
    fn stale_key_proposes_nothing() {
        let mut s = st(9, 0, 0, 0);
        s.last_delete = NOW - STALE_AFTER - 1;
        assert!(
            score(
                &news(),
                &one("from:news@shop.example", s),
                &HashMap::new(),
                NOW
            )
            .is_none()
        );
    }

    #[test]
    fn sensitive_category_needs_more() {
        let mut f = news();
        f.category = Some("finance".into());
        let k = "from:news@shop.example";
        // 7 deletes: p = 7/9 + .05 = 0.83, but finance needs 0.92 and du >= 8.
        assert!(score(&f, &one(k, st(7, 0, 0, 0)), &HashMap::new(), NOW).is_none());
        // 12: 12/14 + .05 = 0.907 < 0.92.
        assert!(score(&f, &one(k, st(12, 0, 0, 0)), &HashMap::new(), NOW).is_none());
        // 20: 20/22 + .05 = 0.959.
        assert!(score(&f, &one(k, st(20, 0, 0, 0)), &HashMap::new(), NOW).is_some());
    }

    #[test]
    fn each_hard_exclusion() {
        let stats = one("from:news@shop.example", st(20, 0, 0, 0));
        let base = news();
        assert!(score(&base, &stats, &HashMap::new(), NOW).is_some());
        type Set = Box<dyn Fn(&mut ThreadFacts)>;
        let cases: Vec<(Reason, Set)> = vec![
            (
                Reason::Container,
                Box::new(|f| f.container = "screener".into()),
            ),
            (Reason::Container, Box::new(|f| f.container = "done".into())),
            (Reason::NoSender, Box::new(|f| f.from_addr.clear())),
            (Reason::Mine, Box::new(|f| f.any_mine = true)),
            (Reason::WroteTo, Box::new(|f| f.wrote_to_sender = true)),
            (
                Reason::Human,
                Box::new(|f| {
                    f.unsub = false;
                    f.container = "needs-answer".into();
                }),
            ),
            (Reason::Read, Box::new(|f| f.read = true)),
            (Reason::NeedsAction, Box::new(|f| f.needs_action = true)),
            (Reason::Pinned, Box::new(|f| f.pinned = true)),
            (Reason::Snoozed, Box::new(|f| f.snoozed = true)),
            (Reason::Reminder, Box::new(|f| f.reminder = true)),
            (Reason::Todo, Box::new(|f| f.todo = true)),
            (Reason::Dev, Box::new(|f| f.dev = true)),
            (Reason::Label, Box::new(|f| f.user_label = true)),
            (Reason::Invite, Box::new(|f| f.ics = true)),
            (Reason::Attachment, Box::new(|f| f.attachment = true)),
            (Reason::Rule, Box::new(|f| f.rule_needs_answer = true)),
            (Reason::Rule, Box::new(|f| f.smart_needs_action = true)),
        ];
        for (want, set) in cases {
            let mut f = base.clone();
            set(&mut f);
            assert_eq!(excluded(&f), Some(want));
            assert!(
                score(&f, &stats, &HashMap::new(), NOW).is_none(),
                "{want:?}"
            );
        }
        // A human sender outside Needs answer (e.g. Feed) is not excluded by that rule.
        let mut f = base.clone();
        f.unsub = false;
        assert_eq!(excluded(&f), None);
    }

    #[test]
    fn verdicts_silence() {
        let f = news();
        let stats = one("from:news@shop.example", st(20, 0, 0, 0));
        let v = |k: &str, keeps, at| HashMap::from([(k.to_string(), Verdict { keeps, at })]);
        // Thread verdict: never.
        assert!(score(&f, &stats, &v("thread:7", 1, 0), NOW).is_none());
        // First key Keep: 30 days off, then back.
        let k = "from:news@shop.example";
        assert!(score(&f, &stats, &v(k, 1, NOW - 86_400), NOW).is_none());
        assert!(score(&f, &stats, &v(k, 1, NOW - KEEP_OFF - 1), NOW).is_some());
        // Second Keep: never.
        assert!(score(&f, &stats, &v(k, 2, NOW - 400 * 86_400), NOW).is_none());
        // A verdict on any key of the thread silences it.
        assert!(score(&f, &stats, &v("domain:shop.example", 2, 0), NOW).is_none());
    }

    #[test]
    fn key_kind_parses() {
        assert_eq!(key_kind("stack:tpl:a:b"), Some(KeyKind::Stack));
        assert_eq!(key_kind("thread:4"), None);
    }
}
