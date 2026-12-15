//! Gmail-like search operators (docs/workflow-api.md, "Search"). Pure: parsing, canonical
//! text editing for the chip bar. SQL lives in `db::search`.
//!
//! `in:` `from:` `to:` `cc:` `subject:` `label:` `has:attachment` `is:` `older_than:`
//! `newer_than:` `before:` `after:` `filename:` `category:` `project:` `sort:`, quoted phrases, `-` negation.
//! Anything unknown (or an operator with a bad value) is plain text.

use super::Container;

/// Result order. Default: `Best` (text relevance with a recency boost; newest first when the
/// query has no words).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Best,
    Newest,
    Oldest,
}

impl Sort {
    pub const ALL: [Sort; 3] = [Sort::Best, Sort::Newest, Sort::Oldest];

    pub fn token(self) -> &'static str {
        match self {
            Sort::Best => "best",
            Sort::Newest => "newest",
            Sort::Oldest => "oldest",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Sort::Best => "Best",
            Sort::Newest => "Newest",
            Sort::Oldest => "Oldest",
        }
    }

    fn parse(v: &str) -> Option<Self> {
        match v {
            "best" | "relevance" | "rank" => Some(Sort::Best),
            "newest" | "new" | "date" => Some(Sort::Newest),
            "oldest" | "old" => Some(Sort::Oldest),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Sort::Best => Sort::Newest,
            Sort::Newest => Sort::Oldest,
            Sort::Oldest => Sort::Best,
        }
    }
}

/// Where to look (`in:`). Several `in:` are ORed. None given: everything but trash and spam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Every container except Done.
    Inbox,
    Container(Container),
    Trash,
    Spam,
    /// Threads with a message from one of my addresses.
    Sent,
    Anywhere,
}

impl Scope {
    fn parse(v: &str) -> Option<Self> {
        Some(match v {
            "inbox" => Scope::Inbox,
            "archive" | "archived" | "done" => Scope::Container(Container::Done),
            "trash" | "bin" | "deleted" => Scope::Trash,
            "spam" | "junk" => Scope::Spam,
            "sent" => Scope::Sent,
            "anywhere" | "all" => Scope::Anywhere,
            "screener" => Scope::Container(Container::Screener),
            "needs-answer" | "needs_answer" | "answer" | "needs" => {
                Scope::Container(Container::NeedsAnswer)
            }
            "waiting" => Scope::Container(Container::Waiting),
            "feed" => Scope::Container(Container::Feed),
            "paper-trail" | "paper_trail" | "records" => Scope::Container(Container::PaperTrail),
            _ => return None,
        })
    }
}

/// One search condition. Text is matched with FTS; the rest are SQL conditions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cond {
    /// Word (prefix-matched when `prefix`) or quoted phrase.
    Text {
        text: String,
        prefix: bool,
    },
    /// `from:x`; `x = "me"` means my addresses.
    From(String),
    To(String),
    Cc(String),
    Subject(String),
    Label(String),
    /// `project:acme` (lower case; `-` stands for a space): Gmail label `Projects/<name>`.
    Project(String),
    Filename(String),
    /// `category:<id>` or `category:none` (sender category, resolved by the search).
    Category(String),
    HasAttachment,
    Unread,
    Read,
    Starred,
    Snoozed,
    Muted,
    Needs,
    /// Message older than this many seconds.
    OlderThan(i64),
    NewerThan(i64),
    /// Message before / on-or-after this unix time (UTC midnight).
    Before(i64),
    After(i64),
    /// `a OR b`: any alternative holds (positive clauses only).
    Any(Vec<Clause>),
    /// A message larger / smaller than this many bytes (`larger:` / `size:` / `smaller:`).
    Larger(i64),
    Smaller(i64),
}

impl Cond {
    /// A word / phrase, or an `OR` group of only those: handled by the FTS `MATCH`.
    pub fn is_fts(&self) -> bool {
        match self {
            Cond::Text { .. } => true,
            Cond::Any(alts) => alts
                .iter()
                .all(|a| !a.neg && matches!(a.cond, Cond::Text { .. })),
            _ => false,
        }
    }

    /// Matched per message (all positive message conditions hold for one message).
    pub fn per_message(&self) -> bool {
        if let Cond::Any(alts) = self {
            return alts.iter().all(|a| a.cond.per_message());
        }
        !matches!(
            self,
            Cond::Label(_)
                | Cond::Project(_)
                | Cond::Unread
                | Cond::Read
                | Cond::Starred
                | Cond::Snoozed
                | Cond::Muted
                | Cond::Needs
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clause {
    pub cond: Cond,
    pub neg: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Query {
    pub clauses: Vec<Clause>,
    pub scopes: Vec<Scope>,
    pub sort: Sort,
    /// `sort:` was written (otherwise the default applies).
    pub sort_given: bool,
}

impl Query {
    /// Nothing to search for (empty, or only `sort:`).
    pub fn is_empty(&self) -> bool {
        self.clauses.is_empty() && self.scopes.is_empty()
    }

    pub fn has(&self, c: &Cond) -> bool {
        self.clauses.iter().any(|x| !x.neg && &x.cond == c)
    }

    /// Free-text terms present (relevance is meaningful).
    pub fn has_text(&self) -> bool {
        self.clauses.iter().any(|c| !c.neg && c.cond.is_fts())
    }
}

/// One raw token: optional `-`, a `key:` (lowercased) and the value (quotes removed).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Token {
    raw: String,
    neg: bool,
    key: Option<String>,
    value: String,
    quoted: bool,
}

/// Split into tokens; `"…"` keeps spaces (also after `key:`); an unclosed quote runs to the end.
fn tokens(input: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = input.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        if chars.peek().is_none() {
            break;
        }
        let mut raw = String::new();
        let mut in_quote = false;
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() && !in_quote {
                break;
            }
            if c == '"' {
                in_quote = !in_quote;
            }
            raw.push(c);
            chars.next();
        }
        out.push(token(raw));
    }
    out
}

fn token(raw: String) -> Token {
    let (neg, body) = match raw.strip_prefix('-') {
        Some(b) if !b.is_empty() => (true, b),
        _ => (false, raw.as_str()),
    };
    let (key, rest) = match body.split_once(':') {
        Some((k, v))
            if !k.is_empty()
                && !k.contains('"')
                && k.chars().all(|c| c.is_ascii_alphabetic() || c == '_') =>
        {
            (Some(k.to_ascii_lowercase()), v)
        }
        _ => (None, body),
    };
    let quoted = rest.starts_with('"');
    let value = rest.replace('"', "");
    Token {
        raw,
        neg,
        key,
        value,
        quoted,
    }
}

/// `2d`, `3m`, `1y` (also `h`, `w`) → seconds.
pub fn parse_age(v: &str) -> Option<i64> {
    let v = v.trim().to_ascii_lowercase();
    let unit = v.chars().last()?;
    let n: i64 = v[..v.len() - unit.len_utf8()].parse().ok()?;
    let secs = match unit {
        'h' => 3600,
        'd' => 86_400,
        'w' => 7 * 86_400,
        'm' => 30 * 86_400,
        'y' => 365 * 86_400,
        _ => return None,
    };
    (n >= 0).then(|| n.saturating_mul(secs))
}

/// `500`, `10k`, `5M`, `5MB` (1024 multiples) → bytes.
pub fn parse_size(v: &str) -> Option<i64> {
    let v = v.trim().to_ascii_lowercase();
    let v = v.strip_suffix('b').filter(|r| !r.is_empty()).unwrap_or(&v);
    let (num, mul) = match v.chars().last()? {
        'k' => (&v[..v.len() - 1], 1024),
        'm' => (&v[..v.len() - 1], 1024 * 1024),
        _ => (v, 1),
    };
    let n: i64 = num.parse().ok()?;
    (n >= 0).then(|| n.saturating_mul(mul))
}

/// `YYYY-MM-DD` or `YYYY/MM/DD` (also `YYYY/M/D`) → unix time of that UTC midnight.
pub fn parse_date(v: &str) -> Option<i64> {
    let parts: Vec<&str> = v.split(['-', '/']).collect();
    let [y, m, d] = parts.as_slice() else {
        return None;
    };
    let (y, m, d): (i64, i64, i64) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if !(1970..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from civil (Howard Hinnant).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468) * 86_400)
}

fn cond_for(key: &str, value: &str) -> Option<Cond> {
    let v = value.trim();
    if v.is_empty() {
        return None;
    }
    let lv = v.to_ascii_lowercase();
    Some(match key {
        "from" => Cond::From(lv),
        "to" => Cond::To(lv),
        "cc" => Cond::Cc(lv),
        "subject" => Cond::Subject(v.to_string()),
        "label" => Cond::Label(v.to_string()),
        "project" => Cond::Project(super::projects::slug(v)),
        "filename" => Cond::Filename(v.to_string()),
        "category" => {
            if lv != "none" && lv.parse::<super::categories::Category>().is_err() {
                return None;
            }
            Cond::Category(lv)
        }
        "has" => match lv.as_str() {
            "attachment" | "attachments" | "attach" => Cond::HasAttachment,
            _ => return None,
        },
        "is" => match lv.as_str() {
            "unread" => Cond::Unread,
            "read" => Cond::Read,
            "starred" | "pinned" | "set-aside" => Cond::Starred,
            "snoozed" => Cond::Snoozed,
            "muted" => Cond::Muted,
            "needs" | "needs-you" => Cond::Needs,
            "todo" | "to-do" => Cond::Label(super::thread_state::TODO_LABEL.to_string()),
            _ => return None,
        },
        "older_than" | "older" => Cond::OlderThan(parse_age(v)?),
        "newer_than" | "newer" => Cond::NewerThan(parse_age(v)?),
        "before" => Cond::Before(parse_date(v)?),
        "after" => Cond::After(parse_date(v)?),
        "larger" | "size" => Cond::Larger(parse_size(v)?),
        "smaller" => Cond::Smaller(parse_size(v)?),
        _ => return None,
    })
}

/// What one token turned into, before `OR` groups are built.
enum Item {
    Clause(Clause),
    Scope(Scope),
    Sort(Sort),
    Or,
}

fn text_clause(text: String) -> Clause {
    Clause {
        cond: Cond::Text {
            text,
            prefix: false,
        },
        neg: false,
    }
}

/// Parse a search box query.
pub fn parse(input: &str) -> Query {
    let mut q = Query::default();
    let toks = tokens(input);
    let mut items = Vec::new();
    for t in &toks {
        if t.key.is_none() && !t.neg && !t.quoted && t.raw == "OR" {
            items.push(Item::Or);
            continue;
        }
        match t.key.as_deref() {
            Some("in") if !t.neg => {
                if let Some(s) = Scope::parse(&t.value.to_ascii_lowercase()) {
                    items.push(Item::Scope(s));
                    continue;
                }
            }
            Some("sort") if !t.neg => {
                if let Some(s) = Sort::parse(&t.value.to_ascii_lowercase()) {
                    items.push(Item::Sort(s));
                    continue;
                }
            }
            Some(k) => {
                if let Some(cond) = cond_for(k, &t.value) {
                    items.push(Item::Clause(Clause { cond, neg: t.neg }));
                    continue;
                }
            }
            None => {}
        }
        // Plain text (also unknown operators: `foo:bar` searches those words).
        let text = if t.key.is_some() {
            t.raw.trim_start_matches('-').replace('"', "")
        } else {
            t.value.clone()
        };
        if !text.chars().any(char::is_alphanumeric) {
            continue;
        }
        items.push(Item::Clause(Clause {
            cond: Cond::Text {
                text,
                prefix: false,
            },
            neg: t.neg,
        }));
    }
    // Build clauses; `a OR b OR c` (two positive clauses around `OR`) becomes one `Any`.
    let mut joinable = false; // the last pushed clause came from the previous item and is positive
    let mut join_next = false;
    for (i, item) in items.iter().enumerate() {
        match item {
            Item::Or => {
                let next = items.get(i + 1);
                let next_ok = matches!(next, Some(Item::Clause(c)) if !c.neg);
                let beside_op = matches!(next, Some(Item::Scope(_) | Item::Sort(_)))
                    || (i > 0 && matches!(items[i - 1], Item::Scope(_) | Item::Sort(_)));
                if joinable && next_ok {
                    join_next = true;
                } else if beside_op {
                    joinable = false;
                } else {
                    q.clauses.push(text_clause("or".into()));
                    joinable = true;
                }
            }
            Item::Clause(c) => {
                if join_next {
                    join_next = false;
                    if let Some(last) = q.clauses.pop() {
                        let mut alts = match last.cond {
                            Cond::Any(a) => a,
                            _ => vec![last],
                        };
                        alts.push(c.clone());
                        q.clauses.push(Clause {
                            cond: Cond::Any(alts),
                            neg: false,
                        });
                    }
                } else {
                    q.clauses.push(c.clone());
                }
                joinable = !c.neg;
            }
            Item::Scope(s) => {
                if !q.scopes.contains(s) {
                    q.scopes.push(*s);
                }
                joinable = false;
            }
            Item::Sort(s) => {
                q.sort = *s;
                q.sort_given = true;
                joinable = false;
            }
        }
    }
    // The last word typed is prefix-matched (results while typing), unless quoted.
    if let (Some(last), Some(c)) = (toks.last(), q.clauses.last_mut())
        && last.key.is_none()
        && !last.quoted
        && !c.neg
    {
        let target = match &mut c.cond {
            Cond::Any(alts) => alts.last_mut().map(|a| &mut a.cond),
            other => Some(other),
        };
        if let Some(Cond::Text { prefix, .. }) = target {
            *prefix = true;
        }
    }
    q
}

/// Spelling variants of one lowercase word that the index may hold instead: `ae/oe/ue` fold to
/// `a/o/u`, `ä/ö/ü` spell out as `ae/oe/ue`, `ß` and `ss` swap. The word itself comes first.
pub fn variants(word: &str) -> Vec<String> {
    let w = word.to_lowercase();
    let mut out = vec![w.clone()];
    if w.chars().any(char::is_whitespace) {
        return out;
    }
    let expand = w
        .replace('ä', "ae")
        .replace('ö', "oe")
        .replace('ü', "ue")
        .replace('ß', "ss");
    let fold = w.replace("ae", "a").replace("oe", "o").replace("ue", "u");
    let eszett = w.replace("ss", "ß");
    for v in [expand, fold, eszett] {
        if !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

/// One FTS5 term for a word or phrase: quoted (safe), `*` when prefix-matched; a word with
/// spelling variants becomes `("a"* OR "b"*)`.
pub fn fts_text(text: &str, prefix: bool) -> String {
    let t = text.replace('"', "");
    let star = if prefix { "*" } else { "" };
    let vs = variants(&t);
    if vs.len() == 1 {
        return format!("\"{t}\"{star}");
    }
    // A folded form (`due` -> `du`) is a whole-word match only: as a prefix it would match
    // `during`.
    let fold = t
        .to_lowercase()
        .replace("ae", "a")
        .replace("oe", "o")
        .replace("ue", "u");
    let parts: Vec<String> = vs
        .iter()
        .map(|v| {
            let s = if prefix && *v == fold { "" } else { star };
            format!("\"{v}\"{s}")
        })
        .collect();
    format!("({})", parts.join(" OR "))
}

/// Lowercase positive words of the query (variants included, phrases split into words), for
/// highlighting the results.
pub fn highlight_words(q: &Query) -> Vec<String> {
    fn collect(c: &Clause, out: &mut Vec<String>) {
        if c.neg {
            return;
        }
        match &c.cond {
            Cond::Text { text, .. } => {
                let words: Vec<&str> = text.split_whitespace().collect();
                let single = words.len() <= 1;
                for w in words {
                    let vs = if single {
                        variants(w)
                    } else {
                        vec![w.to_lowercase()]
                    };
                    for v in vs {
                        let v = v.replace('"', "");
                        if !v.is_empty() && !out.contains(&v) {
                            out.push(v);
                        }
                    }
                }
            }
            Cond::Any(alts) => alts.iter().for_each(|a| collect(a, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    q.clauses.iter().for_each(|c| collect(c, &mut out));
    out
}

/// Is `raw` the token for `key` (any value; `None` key matches nothing)?
fn has_key(t: &Token, key: &str) -> bool {
    !t.neg && t.key.as_deref() == Some(key)
}

fn join(toks: &[Token]) -> String {
    toks.iter()
        .map(|t| t.raw.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Toggle one operator token (`is:unread`, `has:attachment`, `from:me`): removed when
/// present (case-insensitive), else appended. `partners` (same key, other values) are removed
/// when turning it on, e.g. `is:read` for `is:unread`, `newer_than:30d` for `newer_than:7d`.
pub fn toggle(input: &str, op: &str, partners: &[&str]) -> String {
    let toks = tokens(input);
    let on = toks
        .iter()
        .any(|t| !t.neg && t.raw.eq_ignore_ascii_case(op));
    let mut keep: Vec<Token> = toks
        .into_iter()
        .filter(|t| {
            let r = t.raw.to_ascii_lowercase();
            r != op.to_ascii_lowercase()
                && (on || !partners.iter().any(|p| p.eq_ignore_ascii_case(&r)))
        })
        .collect();
    if !on {
        keep.push(token(op.to_string()));
    }
    join(&keep)
}

/// Set the single value of `key` (`sort`, `in`): every `key:` token is removed, then
/// `key:value` appended when given.
pub fn set_key(input: &str, key: &str, value: Option<&str>) -> String {
    let mut keep: Vec<Token> = tokens(input)
        .into_iter()
        .filter(|t| !has_key(t, key))
        .collect();
    if let Some(v) = value {
        keep.push(token(format!("{key}:{v}")));
    }
    join(&keep)
}

/// Value of the first `key:` token as written (`in:feed` → `feed`).
pub fn key_value(input: &str, key: &str) -> Option<String> {
    tokens(input)
        .into_iter()
        .find(|t| has_key(t, key))
        .map(|t| t.value.to_ascii_lowercase())
}

/// Legacy `?f=` quick-filter tokens on `/search` → operators appended to the query.
pub fn legacy_filters(input: &str, f: &str) -> String {
    let mut q = input.trim().to_string();
    for t in f.split([',', ' ']) {
        let op = match t.trim() {
            "unread" => "is:unread",
            "read" => "is:read",
            "attach" => "has:attachment",
            "day" => "newer_than:1d",
            "old" => "older_than:14d",
            "needs" => "is:needs",
            _ => continue,
        };
        if !tokens(&q).iter().any(|x| x.raw.eq_ignore_ascii_case(op)) {
            q.push(' ');
            q.push_str(op);
        }
    }
    q.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str, prefix: bool) -> Cond {
        Cond::Text {
            text: t.into(),
            prefix,
        }
    }

    fn conds(q: &Query) -> Vec<(Cond, bool)> {
        q.clauses.iter().map(|c| (c.cond.clone(), c.neg)).collect()
    }

    #[test]
    fn plain_words_last_is_prefix() {
        let q = parse("dinner fri");
        assert_eq!(
            conds(&q),
            vec![(text("dinner", false), false), (text("fri", true), false)]
        );
        assert_eq!(q.sort, Sort::Best);
        assert!(q.scopes.is_empty());
        assert!(parse("   ").is_empty());
    }

    #[test]
    fn operators_and_phrases() {
        let q = parse(
            r#"from:Ann@X.com to:me cc:bob subject:"q3 plan" label:Work has:attachment "big deal" -spam filename:pdf"#,
        );
        assert_eq!(
            conds(&q),
            vec![
                (Cond::From("ann@x.com".into()), false),
                (Cond::To("me".into()), false),
                (Cond::Cc("bob".into()), false),
                (Cond::Subject("q3 plan".into()), false),
                (Cond::Label("Work".into()), false),
                (Cond::HasAttachment, false),
                (text("big deal", false), false),
                (text("spam", false), true),
                (Cond::Filename("pdf".into()), false),
            ]
        );
    }

    #[test]
    fn project_operator_is_lower_case_with_dashes() {
        let q = parse("project:Acme -project:Big-Deal project:\"My Co\" project:");
        assert_eq!(
            conds(&q),
            vec![
                (Cond::Project("acme".into()), false),
                (Cond::Project("big-deal".into()), true),
                (Cond::Project("my-co".into()), false),
                (text("project:", false), false),
            ]
        );
        assert!(!Cond::Project("a".into()).per_message());
    }

    #[test]
    fn is_todo_is_the_to_do_label() {
        let q = parse("is:todo -is:TODO");
        assert_eq!(
            conds(&q),
            vec![
                (Cond::Label("To do".into()), false),
                (Cond::Label("To do".into()), true)
            ]
        );
    }

    #[test]
    fn is_scopes_and_negation() {
        let q = parse("is:unread -is:starred in:inbox in:Needs-Answer in:records -from:me");
        assert_eq!(
            conds(&q),
            vec![
                (Cond::Unread, false),
                (Cond::Starred, true),
                (Cond::From("me".into()), true)
            ]
        );
        assert_eq!(
            q.scopes,
            vec![
                Scope::Inbox,
                Scope::Container(Container::NeedsAnswer),
                Scope::Container(Container::PaperTrail)
            ]
        );
        for (s, want) in [
            ("in:archive", Scope::Container(Container::Done)),
            ("in:done", Scope::Container(Container::Done)),
            ("in:trash", Scope::Trash),
            ("in:spam", Scope::Spam),
            ("in:sent", Scope::Sent),
            ("in:anywhere", Scope::Anywhere),
            ("in:screener", Scope::Container(Container::Screener)),
            ("in:feed", Scope::Container(Container::Feed)),
            ("in:waiting", Scope::Container(Container::Waiting)),
        ] {
            assert_eq!(parse(s).scopes, vec![want], "{s}");
        }
    }

    #[test]
    fn dates_and_ages() {
        assert_eq!(parse_age("2d"), Some(2 * 86_400));
        assert_eq!(parse_age("3m"), Some(90 * 86_400));
        assert_eq!(parse_age("1y"), Some(365 * 86_400));
        assert_eq!(parse_age("x"), None);
        assert_eq!(parse_age("d"), None);
        assert_eq!(parse_date("1970-01-02"), Some(86_400));
        assert_eq!(parse_date("2024/03/01"), Some(1_709_251_200));
        assert_eq!(parse_date("2024-3-1"), Some(1_709_251_200));
        assert_eq!(parse_date("2024-13-01"), None);
        let q = parse("older_than:2d newer_than:1y before:2024/03/01 after:2024-01-01");
        assert_eq!(
            conds(&q),
            vec![
                (Cond::OlderThan(2 * 86_400), false),
                (Cond::NewerThan(365 * 86_400), false),
                (Cond::Before(1_709_251_200), false),
                (Cond::After(1_704_067_200), false),
            ]
        );
    }

    #[test]
    fn size_operators() {
        assert_eq!(parse_size("500"), Some(500));
        assert_eq!(parse_size("5M"), Some(5 * 1024 * 1024));
        assert_eq!(parse_size("10mb"), Some(10 * 1024 * 1024));
        assert_eq!(parse_size("2k"), Some(2048));
        assert_eq!(parse_size("1KB"), Some(1024));
        assert_eq!(parse_size("big"), None);
        assert_eq!(parse_size("M"), None);
        let q = parse("larger:5M size:1k smaller:10 -larger:2m larger:huge");
        assert_eq!(
            conds(&q),
            vec![
                (Cond::Larger(5 * 1024 * 1024), false),
                (Cond::Larger(1024), false),
                (Cond::Smaller(10), false),
                (Cond::Larger(2 * 1024 * 1024), true),
                (text("larger:huge", false), false),
            ]
        );
        let q = parse(r#"label:"Size/10MB+" label:Size/1MB+"#);
        assert_eq!(
            conds(&q),
            vec![
                (Cond::Label("Size/10MB+".into()), false),
                (Cond::Label("Size/1MB+".into()), false),
            ]
        );
    }

    #[test]
    fn category_operator() {
        let q = parse("category:Finance -category:none category:bogus");
        assert_eq!(
            conds(&q),
            vec![
                (Cond::Category("finance".into()), false),
                (Cond::Category("none".into()), true),
                (text("category:bogus", false), false),
            ]
        );
    }

    #[test]
    fn unknown_or_bad_operators_are_text() {
        let q = parse("foo:bar is:weird older_than:soon in:nowhere");
        assert_eq!(
            conds(&q),
            vec![
                (text("foo:bar", false), false),
                (text("is:weird", false), false),
                (text("older_than:soon", false), false),
                (text("in:nowhere", false), false),
            ]
        );
        // A lone `-`, an empty value and an unclosed quote do not break parsing.
        let q = parse(r#"- from: "half open"#);
        assert_eq!(
            conds(&q),
            vec![
                (text("from:", false), false),
                (text("half open", false), false)
            ]
        );
        assert!(!parse("a:b").is_empty());
    }

    #[test]
    fn sort_operator() {
        let q = parse("invoice sort:oldest");
        assert_eq!((q.sort, q.sort_given), (Sort::Oldest, true));
        assert_eq!(conds(&q), vec![(text("invoice", false), false)]);
        assert!(parse("sort:relevance").is_empty());
        assert!(parse("sort:best").sort_given);
        assert_eq!(Sort::Best.next(), Sort::Newest);
        assert_eq!(Sort::Newest.next(), Sort::Oldest);
        assert_eq!(Sort::Oldest.next(), Sort::Best);
        assert_eq!(parse("a sort:rank").sort, Sort::Best);
        assert_eq!(Sort::Best.token(), "best");
        assert!(q.has_text());
        assert!(!parse("is:unread").has_text());
    }

    #[test]
    fn toggle_and_set_key_edit_the_text() {
        assert_eq!(
            toggle("invoice", "is:unread", &["is:read"]),
            "invoice is:unread"
        );
        assert_eq!(toggle("invoice IS:UNREAD x", "is:unread", &[]), "invoice x");
        assert_eq!(
            toggle("a is:read", "is:unread", &["is:read"]),
            "a is:unread"
        );
        assert_eq!(
            toggle(
                r#"subject:"q3 plan" newer_than:30d"#,
                "newer_than:7d",
                &["newer_than:30d"]
            ),
            r#"subject:"q3 plan" newer_than:7d"#
        );
        assert_eq!(toggle("", "from:me", &[]), "from:me");
        assert_eq!(
            set_key("x in:feed in:done", "in", Some("trash")),
            "x in:trash"
        );
        assert_eq!(
            set_key("x in:feed sort:oldest", "in", None),
            "x sort:oldest"
        );
        assert_eq!(key_value("x In:Feed", "in").as_deref(), Some("feed"));
        assert_eq!(key_value("x -in:feed", "in"), None);
    }

    #[test]
    fn legacy_f_tokens_become_operators() {
        assert_eq!(
            legacy_filters("bill", "unread,attach,known"),
            "bill is:unread has:attachment"
        );
        assert_eq!(legacy_filters("bill is:unread", "unread"), "bill is:unread");
        assert_eq!(legacy_filters("", "day"), "newer_than:1d");
    }

    fn any(alts: Vec<Cond>) -> Cond {
        Cond::Any(
            alts.into_iter()
                .map(|cond| Clause { cond, neg: false })
                .collect(),
        )
    }

    #[test]
    fn or_groups() {
        let q = parse("invoice OR bill");
        assert_eq!(
            conds(&q),
            vec![(any(vec![text("invoice", false), text("bill", true)]), false)]
        );
        let q = parse("a OR b OR c x");
        assert_eq!(
            conds(&q),
            vec![
                (
                    any(vec![text("a", false), text("b", false), text("c", false)]),
                    false
                ),
                (text("x", true), false)
            ]
        );
        let q = parse("from:ann OR from:bob is:unread");
        assert_eq!(
            conds(&q),
            vec![
                (
                    any(vec![Cond::From("ann".into()), Cond::From("bob".into())]),
                    false
                ),
                (Cond::Unread, false)
            ]
        );
        assert!(q.has(&Cond::Unread));
        assert!(parse("a OR b").has_text());
        assert!(!parse("from:a OR from:b").has_text());
    }

    #[test]
    fn stray_or_is_text_or_dropped() {
        for (input, want) in [
            ("OR a", vec!["or", "a"]),
            ("a OR", vec!["a", "or"]),
            ("OR", vec!["or"]),
            ("a OR -b", vec!["a", "or", "b"]),
            ("a or b", vec!["a", "or", "b"]),
            ("a \"OR\" b", vec!["a", "OR", "b"]),
        ] {
            let got: Vec<String> = parse(input)
                .clauses
                .iter()
                .map(|c| match &c.cond {
                    Cond::Text { text, .. } => text.clone(),
                    o => panic!("{input}: {o:?}"),
                })
                .collect();
            assert_eq!(got, want, "{input}");
        }
        let q = parse("a OR in:feed");
        assert_eq!(conds(&q), vec![(text("a", false), false)]);
        assert_eq!(q.scopes.len(), 1);
        let q = parse("sort:oldest OR a");
        assert_eq!(conds(&q), vec![(text("a", true), false)]);
        assert!(parse("a OR -b").clauses[2].neg);
    }

    #[test]
    fn spelling_variants() {
        assert_eq!(variants("Mueller"), vec!["mueller", "muller"]);
        assert_eq!(variants("Müller"), vec!["müller", "mueller"]);
        assert_eq!(variants("Strasse"), vec!["strasse", "straße"]);
        assert_eq!(variants("Straße"), vec!["straße", "strasse"]);
        assert_eq!(variants("invoice"), vec!["invoice"]);
        assert_eq!(variants("two words"), vec!["two words"]);
        // The folded form is whole-word only as a prefix (`due` must not match `during`).
        assert_eq!(fts_text("Mueller", true), r#"("mueller"* OR "muller")"#);
        assert_eq!(fts_text("due", true), r#"("due"* OR "du")"#);
        assert_eq!(fts_text("Mueller", false), r#"("mueller" OR "muller")"#);
        assert_eq!(fts_text("plain", false), r#""plain""#);
        assert_eq!(fts_text("a\"b", false), r#""ab""#);
    }

    #[test]
    fn highlight_words_lists_positive_words() {
        let q = parse(r#"Mueller "big deal" -spam a OR b from:x"#);
        assert_eq!(
            highlight_words(&q),
            vec!["mueller", "muller", "big", "deal", "a", "b"]
        );
        assert!(highlight_words(&parse("from:x")).is_empty());
    }
}
