//! Smart rules: conditions over a message + thread, actions folded into [`Effects`].
//!
//! JSON shapes (stored in `smart_rules.conditions_json` / `actions_json`):
//! conditions `{"match":"all"|"any","conditions":[{"field":"from","op":"contains","value":"x"}]}`,
//! actions `[{"type":"add_label","label":"Work"},{"type":"archive"}]`.

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::{Headers, ci_regex};
use crate::db::Container;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MatchMode {
    #[default]
    All,
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    /// Sender address or display name.
    From,
    /// Any To / Cc address.
    To,
    Subject,
    ListId,
    /// Header named by `header`.
    Header,
    GroupKey,
    /// Any user label on the thread.
    HasLabel,
    /// Notice kind of the thread (`threads.notice_kind`: `code`, `ci`, `receipt`, ...).
    Kind,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    /// Case-insensitive substring.
    #[default]
    #[serde(rename = "contains")]
    Contains,
    /// Case-insensitive equality.
    #[serde(rename = "equals")]
    Equals,
    /// Case-insensitive regex (advanced).
    #[serde(rename = "regex")]
    Regex,
    #[serde(rename = "starts_with")]
    StartsWith,
    #[serde(rename = "ends_with")]
    EndsWith,
    /// No text of the field contains the value.
    #[serde(rename = "not_contains")]
    NotContains,
    /// Field missing or blank; takes no value.
    #[serde(rename = "is_empty")]
    IsEmpty,
    /// Field present and not blank; takes no value.
    #[serde(rename = "not_empty")]
    NotEmpty,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub field: Field,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    #[serde(default)]
    pub op: Op,
    #[serde(default)]
    pub value: String,
    /// Invert the result.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub negate: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conditions {
    #[serde(default, rename = "match")]
    pub mode: MatchMode,
    pub conditions: Vec<Condition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    AddLabel {
        label: String,
    },
    RemoveLabel {
        label: String,
    },
    /// Remove `\Inbox` and every `c/*` label (container `done`).
    Archive,
    Move {
        container: Container,
    },
    MarkRead,
    SetNeedsAction {
        value: bool,
    },
    /// Mark the thread as Dev by hand (and give it the `[dev] label`).
    MoveToDev,
    /// Move the thread to Trash (after the usual undo window).
    Delete,
    /// Archive and schedule deletion `days` from now (labels `To be deleted`, `Delete/<date>`).
    DeleteAfter {
        days: u32,
    },
    /// Keep only the newest thread of the stack open: older live threads of the same
    /// `group_key` outside Done move to Done (`ci`: only after an ok run, only ci threads).
    KeepNewest,
}

/// Accumulated result of every matching rule, applied by `db::workflow::apply_effects`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Effects {
    pub add_labels: Vec<String>,
    pub remove_labels: Vec<String>,
    pub container: Option<Container>,
    pub mark_read: bool,
    pub needs_action: Option<bool>,
    /// Move the thread to Dev (manual flag, survives recompute).
    pub dev: bool,
    /// `[dev] label`, set by the caller (`with_dev_label`); added unless already on the thread.
    pub dev_label: Option<String>,
    /// Trash the thread (wins over every other effect).
    pub delete: bool,
    /// Archive and schedule deletion in this many days.
    pub delete_after: Option<u32>,
    /// Move older threads of the stack to Done (`db::notice::keep_newest`).
    pub keep_newest: bool,
}

impl Effects {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Name the Gmail label that mirrors `move_to_dev` (from `[dev] label`).
    pub fn with_dev_label(mut self, label: &str) -> Self {
        self.dev_label = self.dev.then(|| label.to_string());
        self
    }

    /// Fold one action in; later actions win over earlier ones.
    pub fn push(&mut self, a: &Action) {
        match a {
            Action::AddLabel { label } => {
                self.remove_labels.retain(|l| l != label);
                if !self.add_labels.contains(label) {
                    self.add_labels.push(label.clone());
                }
            }
            Action::RemoveLabel { label } => {
                self.add_labels.retain(|l| l != label);
                if !self.remove_labels.contains(label) {
                    self.remove_labels.push(label.clone());
                }
            }
            Action::Archive => self.container = Some(Container::Done),
            Action::Move { container } => self.container = Some(*container),
            Action::MarkRead => self.mark_read = true,
            Action::SetNeedsAction { value } => self.needs_action = Some(*value),
            Action::MoveToDev => self.dev = true,
            Action::Delete => self.delete = true,
            Action::DeleteAfter { days } => self.delete_after = Some(*days),
            Action::KeepNewest => self.keep_newest = true,
        }
    }
}

/// What a rule is evaluated against.
#[derive(Debug, Clone, Copy)]
pub struct RuleInput<'a> {
    pub from_addr: &'a str,
    pub from_name: &'a str,
    /// To + Cc.
    pub to: &'a [String],
    pub subject: &'a str,
    pub headers: &'a Headers,
    pub group_key: Option<&'a str>,
    /// User labels of the thread (and of the message being ingested).
    pub labels: &'a [String],
    /// Notice kind of the thread (`threads.notice_kind`).
    pub kind: Option<&'a str>,
}

#[derive(Debug, Clone)]
enum Matcher {
    Contains(String),
    Equals(String),
    Regex(Regex),
    StartsWith(String),
    EndsWith(String),
    NotContains(String),
    IsEmpty,
    NotEmpty,
}

impl Matcher {
    fn is_match(&self, text: &str) -> bool {
        match self {
            Matcher::Contains(v) => text.to_lowercase().contains(v),
            Matcher::Equals(v) => text.trim().to_lowercase() == *v,
            Matcher::Regex(re) => re.is_match(text),
            Matcher::StartsWith(v) => text.trim_start().to_lowercase().starts_with(v),
            Matcher::EndsWith(v) => text.trim_end().to_lowercase().ends_with(v),
            Matcher::NotContains(v) => !text.to_lowercase().contains(v),
            Matcher::IsEmpty => text.trim().is_empty(),
            Matcher::NotEmpty => !text.trim().is_empty(),
        }
    }

    /// Test every text the field offers (no text = field missing).
    fn test(&self, texts: &[&str]) -> bool {
        match self {
            Matcher::NotContains(_) | Matcher::IsEmpty => texts.iter().all(|t| self.is_match(t)),
            _ => texts.iter().any(|t| self.is_match(t)),
        }
    }
}

#[derive(Debug, Clone)]
struct CompiledCondition {
    field: Field,
    header: String,
    matcher: Matcher,
    negate: bool,
}

/// A validated, compiled rule.
#[derive(Debug, Clone)]
pub struct CompiledRule {
    pub id: i64,
    mode: MatchMode,
    conditions: Vec<CompiledCondition>,
    pub actions: Vec<Action>,
}

/// Check a rule definition; the message names the first problem.
pub fn validate(conditions: &Conditions, actions: &[Action]) -> Result<(), String> {
    compile(0, conditions, actions).map(|_| ())
}

pub fn compile(
    id: i64,
    conditions: &Conditions,
    actions: &[Action],
) -> Result<CompiledRule, String> {
    if conditions.conditions.is_empty() {
        return Err("a rule needs at least one condition".into());
    }
    if actions.is_empty() {
        return Err("a rule needs at least one action".into());
    }
    for a in actions {
        if let Action::DeleteAfter { days } = a
            && !(1..=3650).contains(days)
        {
            return Err("delete after needs 1 to 3650 days".into());
        }
        if let Action::AddLabel { label } | Action::RemoveLabel { label } = a
            && !crate::imap::labels::is_user_label(label.trim())
        {
            return Err(format!("`{label}` is not a user label"));
        }
    }
    let compiled = conditions
        .conditions
        .iter()
        .map(|c| {
            let header = match (c.field, c.header.as_deref().map(str::trim)) {
                (Field::Header, Some(h)) if !h.is_empty() => h.to_ascii_lowercase(),
                (Field::Header, _) => return Err("a header condition needs `header`".to_string()),
                _ => String::new(),
            };
            let matcher = match c.op {
                Op::Contains if c.value.is_empty() => return Err("empty `contains` value".into()),
                Op::Contains => Matcher::Contains(c.value.to_lowercase()),
                Op::Equals => Matcher::Equals(c.value.trim().to_lowercase()),
                Op::Regex => Matcher::Regex(ci_regex(&c.value)?),
                Op::StartsWith | Op::EndsWith | Op::NotContains if c.value.trim().is_empty() => {
                    return Err("this comparison needs a value".into());
                }
                Op::StartsWith => Matcher::StartsWith(c.value.trim().to_lowercase()),
                Op::EndsWith => Matcher::EndsWith(c.value.trim().to_lowercase()),
                Op::NotContains => Matcher::NotContains(c.value.to_lowercase()),
                Op::IsEmpty => Matcher::IsEmpty,
                Op::NotEmpty => Matcher::NotEmpty,
            };
            Ok(CompiledCondition {
                field: c.field,
                header,
                matcher,
                negate: c.negate,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(CompiledRule {
        id,
        mode: conditions.mode,
        conditions: compiled,
        actions: actions.to_vec(),
    })
}

fn one(v: Option<&str>) -> Vec<&str> {
    v.into_iter().collect()
}

impl CompiledRule {
    pub fn matches(&self, m: &RuleInput<'_>) -> bool {
        let test = |c: &CompiledCondition| {
            let hit = match c.field {
                Field::From => c.matcher.test(&[m.from_addr, m.from_name]),
                Field::To => {
                    let t: Vec<&str> = m.to.iter().map(String::as_str).collect();
                    c.matcher.test(&t)
                }
                Field::Subject => c.matcher.test(&[m.subject]),
                Field::ListId => c
                    .matcher
                    .test(&one(m.headers.get("list-id").map(String::as_str))),
                Field::Header => c
                    .matcher
                    .test(&one(m.headers.get(&c.header).map(String::as_str))),
                Field::GroupKey => c.matcher.test(&one(m.group_key)),
                Field::Kind => c.matcher.test(&one(m.kind)),
                Field::HasLabel => {
                    let t: Vec<&str> = m.labels.iter().map(String::as_str).collect();
                    c.matcher.test(&t)
                }
            };
            hit != c.negate
        };
        match self.mode {
            MatchMode::All => self.conditions.iter().all(test),
            MatchMode::Any => self.conditions.iter().any(test),
        }
    }
}

/// Fold the actions of every matching rule, in order.
pub fn evaluate(rules: &[CompiledRule], m: &RuleInput<'_>) -> (Effects, Vec<i64>) {
    let mut eff = Effects::default();
    let mut hits = Vec::new();
    for r in rules.iter().filter(|r| r.matches(m)) {
        hits.push(r.id);
        for a in &r.actions {
            eff.push(a);
        }
    }
    (eff, hits)
}

// ---- rule candidates ("create rule from this email") ------------------------------------

/// Facts of one message a rule can be built from (filled by `db::smart_rules::mail_facts`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct MailFacts {
    pub thrid: i64,
    pub from_addr: String,
    pub from_name: String,
    pub subject: String,
    pub list_id: Option<String>,
    /// First To / Cc address that is one of mine.
    pub to_own: Option<String>,
    pub group_key: Option<String>,
    pub group_title: Option<String>,
}

/// One suggested condition for the rule editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub id: String,
    pub label: String,
    /// Candidates of one group exclude each other (the editor offers one of them).
    pub group: Option<String>,
    pub checked: bool,
    pub condition: Condition,
}

/// Strip leading `Re:` / `Fwd:` / `Fw:` / `AW:` / `WG:` prefixes (repeated, any case).
pub fn strip_subject_prefixes(subject: &str) -> &str {
    let mut s = subject.trim();
    loop {
        let lower = s.to_ascii_lowercase();
        let Some(p) = ["re:", "fwd:", "fw:", "aw:", "wg:"]
            .iter()
            .find(|p| lower.starts_with(**p))
        else {
            return s;
        };
        s = s[p.len()..].trim_start();
    }
}

/// Stable part of a subject whose tokens vary (numbers, ids, dates, `a/b` paths, as in
/// the workflow stack template): `("Build … passed for …", regex)`. The regex matches
/// the constant words in order with anything in place of each `…` (rule regexes are
/// case-insensitive). `None` when nothing varies or nothing is constant.
pub fn subject_template(subject: &str) -> Option<(String, String)> {
    let mut words: Vec<Option<&str>> = Vec::new();
    for tok in subject.split_whitespace() {
        let variable = tok
            .chars()
            .any(|c| c.is_ascii_digit() || c == '/' || c == '@');
        match (variable, words.last()) {
            (true, Some(None)) => {}
            (true, _) => words.push(None),
            (false, _) => words.push(Some(tok)),
        }
    }
    if !words.iter().any(Option::is_some) || !words.iter().any(Option::is_none) {
        return None;
    }
    let title = words
        .iter()
        .map(|w| w.unwrap_or("\u{2026}"))
        .collect::<Vec<_>>()
        .join(" ");
    let parts: Vec<String> = words
        .iter()
        .map(|w| w.map_or_else(|| r"\S.*?".to_string(), regex::escape))
        .collect();
    Some((title, format!(r"{}$", parts.join(r"\s+"))))
}

/// Conditions worth offering for a mail, in display order; empty data is skipped.
pub fn mail_candidates(f: &MailFacts) -> Vec<Candidate> {
    let cond = |field, op, value: &str| Condition {
        field,
        header: None,
        op,
        value: value.to_string(),
        negate: false,
    };
    let mut out = Vec::new();
    let mut push = |id: &str, label: String, group: Option<&str>, checked: bool, c: Condition| {
        out.push(Candidate {
            id: id.into(),
            label,
            group: group.map(String::from),
            checked,
            condition: c,
        });
    };
    let addr = f.from_addr.trim();
    if !addr.is_empty() {
        push(
            "from",
            format!("Sender is {addr}"),
            None,
            true,
            cond(Field::From, Op::Equals, addr),
        );
        if let Some((_, dom)) = addr.rsplit_once('@')
            && !dom.is_empty()
        {
            push(
                "domain",
                format!("Sender domain is {dom}"),
                None,
                false,
                cond(Field::From, Op::Regex, &format!("@{}$", regex::escape(dom))),
            );
        }
    }
    let subject = f.subject.trim();
    if !subject.is_empty() {
        push(
            "subject-is",
            format!("Subject is \u{201c}{subject}\u{201d}"),
            Some("subject"),
            false,
            cond(Field::Subject, Op::Equals, subject),
        );
        let core = strip_subject_prefixes(subject);
        if let Some((title, re)) = subject_template(core) {
            push(
                "subject-has",
                format!("Subject matches \u{201c}{title}\u{201d}"),
                Some("subject"),
                false,
                cond(Field::Subject, Op::Regex, &re),
            );
        } else if !core.is_empty() {
            push(
                "subject-has",
                format!("Subject contains \u{201c}{core}\u{201d}"),
                Some("subject"),
                false,
                cond(Field::Subject, Op::Contains, core),
            );
        }
    }
    if let Some(l) = f
        .list_id
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty())
    {
        push(
            "list-id",
            format!("Mailing list {l}"),
            None,
            false,
            cond(Field::ListId, Op::Equals, l),
        );
    }
    if let Some(t) = f.to_own.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        push(
            "to",
            format!("Sent to {t}"),
            None,
            false,
            cond(Field::To, Op::Equals, t),
        );
    }
    if let Some(k) = f.group_key.as_deref().filter(|k| !k.is_empty()) {
        let name = f
            .group_title
            .as_deref()
            .filter(|t| !t.is_empty())
            .unwrap_or(k);
        push(
            "stack",
            format!("In stack {name}"),
            None,
            false,
            cond(Field::GroupKey, Op::Equals, k),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cond(json: &str) -> Conditions {
        serde_json::from_str(json).unwrap()
    }

    fn input<'a>(headers: &'a Headers, labels: &'a [String], to: &'a [String]) -> RuleInput<'a> {
        RuleInput {
            from_addr: "News@Letter.com",
            from_name: "The Letter",
            to,
            subject: "Weekly digest #12",
            headers,
            group_key: Some("domain:letter.com"),
            labels,
            kind: None,
        }
    }

    fn run(json: &str, subject_to: Option<&[String]>) -> bool {
        let h = Headers::default();
        let none: Vec<String> = Vec::new();
        let to = subject_to.unwrap_or(&none);
        let r = compile(1, &cond(json), &[Action::Archive]).unwrap();
        r.matches(&input(&h, &none, to))
    }

    #[test]
    fn plain_ops() {
        let c = |op: &str, v: &str| {
            format!(r#"{{"conditions":[{{"field":"subject","op":"{op}","value":"{v}"}}]}}"#)
        };
        assert!(run(&c("starts_with", "weekly"), None));
        assert!(!run(&c("starts_with", "digest"), None));
        assert!(run(&c("ends_with", "#12"), None));
        assert!(!run(&c("ends_with", "weekly"), None));
        assert!(run(&c("not_contains", "invoice"), None));
        assert!(!run(&c("not_contains", "DIGEST"), None));
        assert!(!run(&c("is_empty", ""), None));
        assert!(run(&c("not_empty", ""), None));
        // Empty ops take no value; a missing header counts as empty.
        let h = r#"{"conditions":[{"field":"header","header":"X-Nope","op":"is_empty"}]}"#;
        assert!(run(h, None));
        let to = r#"{"conditions":[{"field":"to","op":"is_empty"}]}"#;
        assert!(run(to, None));
        assert!(!run(to, Some(&["a@b.c".to_string()])));
        // Old shapes parse unchanged.
        assert!(run(
            r#"{"conditions":[{"field":"subject","value":"digest"}]}"#,
            None
        ));
        // Value is needed for text ops.
        assert!(compile(1, &cond(&c("starts_with", "")), &[Action::Archive]).is_err());
        assert!(compile(1, &cond(&c("not_contains", "")), &[Action::Archive]).is_err());
        assert!(compile(1, &cond(&c("not_empty", "")), &[Action::Archive]).is_ok());
    }

    #[test]
    fn json_shapes_roundtrip() {
        let c = cond(
            r#"{"match":"any","conditions":[{"field":"header","header":"X-Foo","op":"regex","value":"^a"},
                {"field":"subject","value":"x","negate":true}]}"#,
        );
        assert_eq!(c.mode, MatchMode::Any);
        assert_eq!(c.conditions[1].op, Op::Contains);
        let acts: Vec<Action> = serde_json::from_str(
            r#"[{"type":"add_label","label":"News"},{"type":"archive"},{"type":"move","container":"paper-trail"},
                {"type":"mark_read"},{"type":"set_needs_action","value":true}]"#,
        )
        .unwrap();
        assert_eq!(
            acts[2],
            Action::Move {
                container: Container::PaperTrail
            }
        );
        assert_eq!(
            serde_json::to_string(&acts[0]).unwrap(),
            r#"{"type":"add_label","label":"News"}"#
        );
        assert!(serde_json::from_str::<Vec<Action>>(r#"[{"type":"explode"}]"#).is_err());
    }

    #[test]
    fn validation() {
        let ok = cond(r#"{"conditions":[{"field":"from","value":"x"}]}"#);
        assert!(validate(&ok, &[Action::Archive]).is_ok());
        assert!(validate(&ok, &[]).is_err());
        assert!(validate(&cond(r#"{"conditions":[]}"#), &[Action::Archive]).is_err());
        let bad_re = cond(r#"{"conditions":[{"field":"from","op":"regex","value":"("}]}"#);
        assert!(validate(&bad_re, &[Action::Archive]).is_err());
        let no_header = cond(r#"{"conditions":[{"field":"header","value":"x"}]}"#);
        assert!(validate(&no_header, &[Action::Archive]).is_err());
        let sys = Action::AddLabel {
            label: "\\Inbox".into(),
        };
        assert!(validate(&ok, &[sys]).is_err());
        let c = Action::AddLabel {
            label: "c/feed".into(),
        };
        assert!(validate(&ok, &[c]).is_err());
    }

    #[test]
    fn matching_fields_and_modes() {
        let headers = super::super::collect_headers([
            ("List-Id", "Letter <list.letter.com>"),
            ("X-Kind", "promo"),
        ]);
        let labels = vec!["Reading".to_string()];
        let to = vec!["me@x.com".to_string(), "team@corp.com".to_string()];
        let m = input(&headers, &labels, &to);
        let rule = |json: &str| compile(1, &cond(json), &[Action::MarkRead]).unwrap();
        assert!(rule(r#"{"conditions":[{"field":"from","value":"letter.com"}]}"#).matches(&m));
        assert!(
            rule(r#"{"conditions":[{"field":"from","op":"equals","value":"the letter"}]}"#)
                .matches(&m)
        );
        assert!(
            rule(r#"{"conditions":[{"field":"to","op":"equals","value":"TEAM@corp.com"}]}"#)
                .matches(&m)
        );
        assert!(
            rule(r#"{"conditions":[{"field":"subject","op":"regex","value":"digest #\\d+$"}]}"#)
                .matches(&m)
        );
        assert!(rule(r#"{"conditions":[{"field":"list_id","value":"list.letter"}]}"#).matches(&m));
        assert!(rule(r#"{"conditions":[{"field":"header","header":"x-kind","op":"equals","value":"PROMO"}]}"#).matches(&m));
        assert!(
            !rule(r#"{"conditions":[{"field":"header","header":"x-none","value":"a"}]}"#)
                .matches(&m)
        );
        assert!(
            rule(r#"{"conditions":[{"field":"group_key","op":"regex","value":"^domain:"}]}"#)
                .matches(&m)
        );
        assert!(
            rule(r#"{"conditions":[{"field":"has_label","op":"equals","value":"reading"}]}"#)
                .matches(&m)
        );
        assert!(
            !rule(r#"{"conditions":[{"field":"subject","value":"digest","negate":true}]}"#)
                .matches(&m)
        );
        let all = r#"{"conditions":[{"field":"from","value":"letter"},{"field":"subject","value":"nope"}]}"#;
        assert!(!rule(all).matches(&m));
        let any = r#"{"match":"any","conditions":[{"field":"from","value":"letter"},{"field":"subject","value":"nope"}]}"#;
        assert!(rule(any).matches(&m));
    }

    #[test]
    fn effects_fold_in_order() {
        let c = cond(r#"{"conditions":[{"field":"from","value":"letter"}]}"#);
        let miss = cond(r#"{"conditions":[{"field":"from","value":"zzz"}]}"#);
        let r1 = compile(
            1,
            &c,
            &[
                Action::AddLabel {
                    label: "News".into(),
                },
                Action::Move {
                    container: Container::Feed,
                },
            ],
        )
        .unwrap();
        let r2 = compile(2, &miss, &[Action::MarkRead]).unwrap();
        let r3 = compile(
            3,
            &c,
            &[
                Action::Archive,
                Action::RemoveLabel {
                    label: "News".into(),
                },
                Action::SetNeedsAction { value: false },
            ],
        )
        .unwrap();
        let headers = Headers::new();
        let (eff, hits) = evaluate(&[r1, r2, r3], &input(&headers, &[], &[]));
        assert_eq!(hits, vec![1, 3]);
        assert_eq!(
            eff,
            Effects {
                add_labels: vec![],
                remove_labels: vec!["News".into()],
                container: Some(Container::Done),
                mark_read: false,
                needs_action: Some(false),
                ..Effects::default()
            }
        );
        assert!(!eff.is_empty() && Effects::default().is_empty());
    }

    #[test]
    fn move_to_dev_action() {
        let acts: Vec<Action> = serde_json::from_str(r#"[{"type":"move_to_dev"}]"#).unwrap();
        assert_eq!(acts, vec![Action::MoveToDev]);
        assert_eq!(
            serde_json::to_string(&acts[0]).unwrap(),
            r#"{"type":"move_to_dev"}"#
        );
        let ok = cond(r#"{"conditions":[{"field":"from","value":"x"}]}"#);
        assert!(validate(&ok, &acts).is_ok());
        let mut e = Effects::default();
        e.push(&Action::MoveToDev);
        assert!(e.dev && e.dev_label.is_none() && !e.is_empty());
        assert_eq!(e.with_dev_label("Dev").dev_label.as_deref(), Some("Dev"));
    }

    #[test]
    fn delete_actions_validate_days_and_fold() {
        let c = cond(r#"{"conditions":[{"field":"from","value":"x"}]}"#);
        for d in [0, 3651] {
            assert!(validate(&c, &[Action::DeleteAfter { days: d }]).is_err());
        }
        assert!(validate(&c, &[Action::DeleteAfter { days: 30 }]).is_ok());
        assert!(validate(&c, &[Action::Delete]).is_ok());
        let a: Action = serde_json::from_str(r#"{"type":"delete"}"#).unwrap();
        let mut e = Effects::default();
        e.push(&a);
        e.push(&Action::DeleteAfter { days: 9 });
        assert!(e.delete && e.delete_after == Some(9) && !e.is_empty());
    }

    #[test]
    fn candidates_from_a_reply() {
        let f = MailFacts {
            thrid: 1,
            from_addr: "a@news.example.com".into(),
            subject: "Re: FWD: Your receipt".into(),
            list_id: Some("<l.news.example.com>".into()),
            ..Default::default()
        };
        let c = mail_candidates(&f);
        let ids: Vec<_> = c.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            ids,
            ["from", "domain", "subject-is", "subject-has", "list-id"]
        );
        assert_eq!(c[3].condition.value, "Your receipt");
        assert!(c[0].checked && !c[1].checked);
        let re = Regex::new(&c[1].condition.value).unwrap();
        assert!(re.is_match("x@news.example.com") && !re.is_match("x@newsXexample.com"));
    }
}
