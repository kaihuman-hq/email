//! Workflow logic without I/O: grouping ("stacks"), needs-action detection and
//! smart-rule evaluation ([`smart`]). Storage lives in `db::workflow` / `db::smart_rules`.

pub mod deadline;
pub mod delete_after;
pub mod dev;
pub mod notice;
pub mod rsvp_done;
pub mod smart;
pub mod stack_group;
pub mod timers;

use std::collections::BTreeMap;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::config::{Config, GroupRule};

/// Stored message headers: lowercase name → unfolded value (first occurrence).
pub type Headers = BTreeMap<String, String>;

/// A thread's stack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    /// `github`, `npm`, `crates`, `bulk` or a configured kind.
    pub kind: String,
    /// Stable key, e.g. `github:owner/repo`, `npm:left-pad`, `domain:substack.com`.
    pub key: String,
    /// Display title, e.g. `owner/repo`.
    pub title: String,
}

/// What grouping and needs-action look at for one message.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub from_addr: &'a str,
    pub subject: &'a str,
    pub body: &'a str,
    pub headers: &'a Headers,
    /// No stored headers but known bulk (thread in `feed` / feed hint): legacy rows.
    pub bulk_hint: bool,
}

impl Facts<'_> {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }

    /// Mailing-list / bulk mail: `List-Id`, `List-Unsubscribe` or `Precedence: bulk|list|junk`.
    pub fn is_bulk(&self) -> bool {
        self.bulk_hint
            || self.header("list-id").is_some()
            || self.header("list-unsubscribe").is_some()
            || self.header("precedence").is_some_and(|p| {
                ["bulk", "list", "junk"].contains(&p.trim().to_ascii_lowercase().as_str())
            })
    }
}

#[derive(Debug, Clone)]
struct CompiledGroup {
    kind: String,
    from: Option<Regex>,
    list_id: Option<Regex>,
    subject: Option<Regex>,
    header: Option<(String, Option<Regex>)>,
    key: String,
    title: String,
}

/// Compiled grouping and needs-action configuration.
#[derive(Debug, Clone, Default)]
pub struct Engine {
    groups: Vec<CompiledGroup>,
    bulk_by_domain: bool,
    /// Template stacks for machine senders (on with `builtin_groups`).
    auto_templates: bool,
    reasons: Vec<String>,
    body: Vec<Regex>,
    dev: DevDetect,
}

/// Compiled `[dev]` settings: which group kinds and extra senders are dev mail.
#[derive(Debug, Clone, Default)]
struct DevDetect {
    enabled: bool,
    kinds: Vec<String>,
    senders: Vec<String>,
}

/// Case-insensitive regex.
pub fn ci_regex(pattern: &str) -> Result<Regex, String> {
    Regex::new(&format!("(?i){pattern}")).map_err(|e| format!("invalid regex `{pattern}`: {e}"))
}

/// Built-in group rules (after user rules): GitHub per repo, npm / crates.io per package.
pub fn builtin_group_rules() -> Vec<GroupRule> {
    let r = |kind: &str,
             from: Option<&str>,
             list_id: Option<&str>,
             subject: Option<&str>,
             key: &str,
             title: &str| GroupRule {
        kind: kind.into(),
        from: from.map(String::from),
        list_id: list_id.map(String::from),
        subject: subject.map(String::from),
        header: None,
        header_regex: None,
        key: key.into(),
        title: Some(title.into()),
        dev: false,
    };
    vec![
        // `List-ID: owner/repo <repo.owner.github.com>` (owners have no dots; repos may).
        // Only from `@github.com` (exact domain): anyone can send a `List-ID` header.
        r(
            "github",
            Some(r"@github\.com$"),
            Some(r"<(?P<repo>[^<>]+)\.(?P<owner>[^.<>]+)\.github\.com>"),
            None,
            "github:{owner}/{repo}",
            "{owner}/{repo}",
        ),
        // Legacy rows without headers: `[owner/repo] Title (#1)`.
        r(
            "github",
            Some(r"@github\.com$"),
            None,
            Some(r"\[(?P<owner>[\w.-]+)/(?P<repo>[\w.-]+)\]"),
            "github:{owner}/{repo}",
            "{owner}/{repo}",
        ),
        // Scoped packages collapse per scope: `@org/a`, `@org/b@1.2.3` are one stack.
        r(
            "npm",
            Some(r"@(npmjs\.com|npmjs\.org)$"),
            None,
            Some(r"(?:^|[\s`'\x22(\[])(?P<scope>@[a-z0-9][\w.-]*)/[\w.-]+"),
            "npm:{scope}",
            "npm · {scope}",
        ),
        r(
            "npm",
            Some(r"@(npmjs\.com|npmjs\.org)$"),
            None,
            Some(r"(?:^|[\s`'\x22(])(?P<pkg>@?[a-z0-9][\w.-]*(?:/[\w.-]+)?)@\d+\.\d+"),
            "npm:{pkg}",
            "npm · {pkg}",
        ),
        r(
            "npm",
            Some(r"@(npmjs\.com|npmjs\.org)$"),
            None,
            None,
            "npm",
            "npm",
        ),
        r(
            "crates",
            Some(r"@crates\.io$"),
            None,
            Some(r"(?:^|[\s`'\x22(])(?P<pkg>[a-z0-9][\w-]*)@\d+\.\d+"),
            "crates:{pkg}",
            "crates.io · {pkg}",
        ),
        r(
            "crates",
            Some(r"@crates\.io$"),
            None,
            None,
            "crates",
            "crates.io",
        ),
    ]
}

impl Engine {
    /// Compile `[[groups]]` (+ built-ins) and `[workflow]` regexes.
    pub fn from_config(cfg: &Config) -> Result<Self, String> {
        let mut rules = cfg.groups.clone();
        if cfg.workflow.builtin_groups {
            rules.extend(builtin_group_rules());
        }
        let dev_on = cfg.dev.enabled;
        if dev_on {
            if !crate::imap::labels::is_user_label(cfg.dev.label.trim()) {
                return Err(format!(
                    "[dev] label `{}` is not a user label",
                    cfg.dev.label
                ));
            }
            rules.extend(dev::builtin_rules());
        }
        let mut dev_kinds: Vec<String> = dev::builtin_kinds();
        dev_kinds.extend(cfg.groups.iter().filter(|g| g.dev).map(|g| g.kind.clone()));
        let opt = |p: &Option<String>| p.as_deref().map(ci_regex).transpose();
        let groups = rules
            .iter()
            .map(|g| {
                if g.kind.trim().is_empty() || g.key.trim().is_empty() {
                    return Err("[[groups]] needs non-empty `kind` and `key`".to_string());
                }
                if g.header_regex.is_some() && g.header.is_none() {
                    return Err(format!("[[groups]] `{}`: header_regex needs header", g.key));
                }
                Ok(CompiledGroup {
                    kind: g.kind.clone(),
                    from: opt(&g.from)?,
                    list_id: opt(&g.list_id)?,
                    subject: opt(&g.subject)?,
                    header: match &g.header {
                        Some(h) => Some((h.trim().to_ascii_lowercase(), opt(&g.header_regex)?)),
                        None => None,
                    },
                    key: g.key.clone(),
                    title: g.title.clone().unwrap_or_else(|| g.key.clone()),
                })
            })
            .collect::<Result<_, String>>()?;
        let dev = DevDetect {
            enabled: dev_on,
            kinds: dev_kinds,
            senders: cfg
                .dev
                .extra_senders
                .iter()
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect(),
        };
        Ok(Self {
            dev,
            groups,
            bulk_by_domain: cfg.workflow.group_bulk_by_domain,
            auto_templates: cfg.workflow.builtin_groups,
            reasons: cfg
                .workflow
                .needs_action_reasons
                .iter()
                .map(|r| r.trim().to_ascii_lowercase())
                .collect(),
            body: cfg
                .workflow
                .needs_action_body
                .iter()
                .map(|p| ci_regex(p))
                .collect::<Result<_, _>>()?,
        })
    }

    /// The stack a message belongs to; `None` for personal mail.
    pub fn classify(&self, f: &Facts<'_>) -> Option<Group> {
        self.groups
            .iter()
            .find_map(|g| apply_group(g, f))
            .or_else(|| {
                self.extra_dev_sender(f.from_addr)
                    .then(|| sender_domain(f.from_addr))
                    .flatten()
                    .map(|d| Group {
                        kind: dev::EXTRA_KIND.into(),
                        key: format!("dev:{d}"),
                        title: d,
                    })
            })
            .or_else(|| {
                (self.auto_templates && !f.is_bulk())
                    .then(|| auto_template(f))
                    .flatten()
            })
            .or_else(|| {
                (self.bulk_by_domain && f.is_bulk())
                    .then(|| sender_domain(f.from_addr))
                    .flatten()
                    .map(|d| Group {
                        kind: "bulk".into(),
                        key: format!("domain:{d}"),
                        title: d,
                    })
            })
    }

    fn extra_dev_sender(&self, addr: &str) -> bool {
        self.dev.enabled
            && self
                .dev
                .senders
                .iter()
                .any(|p| dev::sender_matches(p, addr))
    }

    /// Developer notification: a dev stack kind (GitHub, npm, crates.io, CI, hosting, ...)
    /// or a sender from `[dev] extra_senders`. Always `false` when `[dev]` is disabled.
    pub fn is_dev(&self, f: &Facts<'_>, group: Option<&Group>) -> bool {
        self.dev.enabled
            && (group.is_some_and(|g| self.dev.kinds.contains(&g.kind))
                || self.extra_dev_sender(f.from_addr))
    }

    /// GitHub mail that asks for the user's action: `X-GitHub-Reason` in the
    /// configured list, or a body matching a configured pattern. Only mail from
    /// `@github.com` (exact domain) or a configured `github` stack counts: the
    /// header alone is attacker-controlled.
    pub fn needs_action(&self, f: &Facts<'_>, group: Option<&Group>) -> bool {
        let github = is_github_sender(f.from_addr) || group.is_some_and(|g| g.kind == "github");
        if !github {
            return false;
        }
        if let Some(r) = f.header("x-github-reason")
            && self
                .reasons
                .iter()
                .any(|x| x == &r.trim().to_ascii_lowercase())
        {
            return true;
        }
        self.body.iter().any(|re| re.is_match(f.body))
    }
}

/// `From` is exactly at `github.com` (no subdomain, no lookalike).
fn is_github_sender(addr: &str) -> bool {
    addr.trim()
        .rsplit_once('@')
        .is_some_and(|(_, d)| d.eq_ignore_ascii_case("github.com"))
}

fn apply_group(g: &CompiledGroup, f: &Facts<'_>) -> Option<Group> {
    let mut caps: BTreeMap<String, String> = BTreeMap::new();
    let mut check = |re: &Option<Regex>, text: Option<&str>| -> bool {
        let Some(re) = re else { return true };
        let Some(c) = text.and_then(|t| re.captures(t)) else {
            return false;
        };
        for name in re.capture_names().flatten() {
            if let Some(m) = c.name(name) {
                caps.insert(name.to_string(), m.as_str().to_string());
            }
        }
        true
    };
    if !check(&g.from, Some(f.from_addr))
        || !check(&g.list_id, f.header("list-id"))
        || !check(&g.subject, Some(f.subject))
    {
        return None;
    }
    if let Some((name, re)) = &g.header {
        let value = f.header(name)?;
        if !check(re, Some(value)) {
            return None;
        }
    }
    if let Some(d) = sender_domain(f.from_addr) {
        caps.entry("domain".into()).or_insert(d);
    }
    caps.entry("from".into())
        .or_insert_with(|| f.from_addr.trim().to_ascii_lowercase());
    let key = fill(&g.key, &caps)?.to_lowercase();
    let title = fill(&g.title, &caps)?;
    Some(Group {
        kind: g.kind.clone(),
        key,
        title,
    })
}

/// Local parts of machine senders (notifications, CI, receipts).
const AUTOMATED_LOCALS: &[&str] = &[
    "noreply",
    "no-reply",
    "no_reply",
    "donotreply",
    "do-not-reply",
    "notifications",
    "notification",
    "notify",
    "alerts",
    "alert",
    "builds",
    "ci",
    "bot",
    "automated",
];

pub fn is_automated(f: &Facts<'_>) -> bool {
    let local = f
        .from_addr
        .trim()
        .rsplit_once('@')
        .map_or("", |(l, _)| l)
        .to_ascii_lowercase();
    AUTOMATED_LOCALS.contains(&local.as_str())
        || no_reply_local(&local)
        || f.header("auto-submitted")
            .is_some_and(|v| !v.trim().eq_ignore_ascii_case("no"))
}

/// A no-reply marker inside a longer local part: `googleplay-noreply`, `noreply+billing`,
/// `no.reply`, `shop_no-reply`, `do_not_reply`. Separators are `-`, `_`, `.` and `+`.
fn no_reply_local(local: &str) -> bool {
    let words: Vec<&str> = local.split(['-', '_', '.', '+']).collect();
    words.iter().any(|w| matches!(*w, "noreply" | "donotreply"))
        || words.windows(2).any(|w| w == ["no", "reply"])
        || words.windows(3).any(|w| w == ["do", "not", "reply"])
}

/// Stack for machine mail whose subjects differ only in tokens (numbers, ids, versions,
/// `a/b` paths): key `tpl:<domain>:<template>`, title the template with `…` for each
/// variable part. Human senders and subjects with nothing constant get no stack.
fn auto_template(f: &Facts<'_>) -> Option<Group> {
    if !is_automated(f) {
        return None;
    }
    let mut subject = f.subject.trim();
    while let Some(rest) = ["re:", "fwd:", "fw:"].iter().find_map(|p| {
        subject
            .get(..p.len())
            .filter(|h| h.eq_ignore_ascii_case(p))
            .map(|_| subject[p.len()..].trim_start())
    }) {
        subject = rest;
    }
    let mut words: Vec<String> = Vec::new();
    let mut literal = false;
    for tok in subject.split_whitespace() {
        let variable = tok
            .chars()
            .any(|c| c.is_ascii_digit() || c == '/' || c == '@');
        if variable {
            if words.last().is_none_or(|w| w != "…") {
                words.push("…".into());
            }
        } else {
            literal = true;
            words.push(tok.to_string());
        }
    }
    // Needs a constant part and a variable part, else it is just a one-off subject.
    if !literal || !words.iter().any(|w| w == "…") {
        return None;
    }
    let title = words.join(" ");
    let domain = sender_domain(f.from_addr)?;
    Some(Group {
        kind: "auto".into(),
        key: format!("tpl:{domain}:{}", title.to_lowercase()),
        title,
    })
}

/// Replace `{name}` placeholders; `None` when one has no value.
fn fill(template: &str, caps: &BTreeMap<String, String>) -> Option<String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let end = after.find('}')?;
        out.push_str(caps.get(&after[..end])?);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// Registrable-ish domain of an address: last two labels, three for `co.uk`-style
/// second-level suffixes. Lowercase; `None` without a domain.
pub fn sender_domain(addr: &str) -> Option<String> {
    let addr = addr.trim().to_ascii_lowercase();
    let (_, domain) = addr.rsplit_once('@')?;
    let labels: Vec<&str> = domain.split('.').filter(|l| !l.is_empty()).collect();
    let n = labels.len();
    if n == 0 {
        return None;
    }
    let take = if n >= 3 && labels[n - 1].len() == 2 && labels[n - 2].len() <= 3 {
        3
    } else {
        2.min(n)
    };
    Some(labels[n - take..].join("."))
}

/// Unfold and trim a raw header value (CRLF + WSP → single space).
pub fn unfold(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Headers not kept (bulky / transport-only); everything else is stored, capped.
const SKIP_HEADERS: &[&str] = &[
    "received",
    "dkim-signature",
    "authentication-results",
    "received-spf",
    "x-received",
    "x-google-smtp-source",
    "x-gm-message-state",
    "x-google-dkim-signature",
    "domainkey-signature",
    "content-type",
    "content-transfer-encoding",
    "mime-version",
];
const MAX_HEADER_VALUE: usize = 512;
const MAX_HEADERS_TOTAL: usize = 8 * 1024;

/// Build the stored header map from (name, raw value) pairs.
pub fn collect_headers<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Headers {
    let mut out = Headers::new();
    let mut total = 0;
    for (name, raw) in pairs {
        let name = name.trim().to_ascii_lowercase();
        if SKIP_HEADERS.contains(&name.as_str())
            || name.starts_with("arc-")
            || name.starts_with("x-ms-")
            || out.contains_key(&name)
        {
            continue;
        }
        let mut value = unfold(raw);
        if let Some((i, _)) = value.char_indices().nth(MAX_HEADER_VALUE) {
            value.truncate(i);
        }
        total += name.len() + value.len();
        if total > MAX_HEADERS_TOTAL {
            break;
        }
        out.insert(name, value);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(extra: &str) -> Config {
        Config::from_toml_str(&format!("[gmail]\nusername = \"me@gmail.com\"\n{extra}")).unwrap()
    }

    fn h(pairs: &[(&str, &str)]) -> Headers {
        collect_headers(pairs.iter().copied())
    }

    fn facts<'a>(
        from: &'a str,
        subject: &'a str,
        body: &'a str,
        headers: &'a Headers,
    ) -> Facts<'a> {
        Facts {
            from_addr: from,
            subject,
            body,
            headers,
            bulk_hint: false,
        }
    }

    #[test]
    fn no_reply_inside_a_longer_local_part_is_automated() {
        let hs = h(&[]);
        let auto = |from| is_automated(&facts(from, "Hi", "", &hs));
        for a in [
            "googleplay-noreply@google.com",
            "googleone-noreply@google.com",
            "noreply+billing@x.com",
            "no.reply@x.de",
            "shop_no-reply@x.de",
            "do_not_reply@x.com",
            "no-reply@vinted.de",
            "notifications@github.com",
        ] {
            assert!(auto(a), "{a}");
        }
        for a in [
            "vasco@pandex.io",
            "marci@x.com",
            "ci-team@x.com",
            "bottle@x.com",
            "info@x.com",
            "noreplies-please@x.com",
        ] {
            assert!(!auto(a), "{a}");
        }
    }

    #[test]
    fn groups_github_by_repo() {
        let e = cfg("").engine();
        let hs = h(&[
            (
                "List-ID",
                "kaihuman-hq/email <email.kaihuman-hq.github.com>",
            ),
            ("X-GitHub-Reason", "subscribed"),
        ]);
        let g = e
            .classify(&facts(
                "notifications@github.com",
                "Re: [kaihuman-hq/email] Fix (#4)",
                "",
                &hs,
            ))
            .unwrap();
        assert_eq!(
            g,
            Group {
                kind: "github".into(),
                key: "github:kaihuman-hq/email".into(),
                title: "kaihuman-hq/email".into()
            }
        );
        // Dotted repo name.
        let hs = h(&[("List-Id", "o/a.b <a.b.o.github.com>")]);
        let g = e
            .classify(&facts("notifications@github.com", "x", "", &hs))
            .unwrap();
        assert_eq!(g.key, "github:o/a.b");
        // Legacy row without headers: subject fallback.
        let none = Headers::new();
        let g = e
            .classify(&facts(
                "notifications@github.com",
                "[Org/Repo] Issue (#1)",
                "",
                &none,
            ))
            .unwrap();
        assert_eq!(
            (g.key.as_str(), g.title.as_str()),
            ("github:org/repo", "Org/Repo")
        );
    }

    #[test]
    fn groups_npm_and_crates() {
        let e = cfg("").engine();
        let none = Headers::new();
        let g = e
            .classify(&facts(
                "support@npmjs.com",
                "Successfully published left-pad@1.3.0",
                "",
                &none,
            ))
            .unwrap();
        assert_eq!((g.kind.as_str(), g.key.as_str()), ("npm", "npm:left-pad"));
        let g = e
            .classify(&facts(
                "support@npmjs.com",
                "Successfully published @scope/pkg@2.0.0",
                "",
                &none,
            ))
            .unwrap();
        assert_eq!(g.key, "npm:@scope");
        let g = e
            .classify(&facts("support@npmjs.com", "Your account", "", &none))
            .unwrap();
        assert_eq!(g.key, "npm");
        let g = e
            .classify(&facts(
                "noreply@crates.io",
                "crates.io: Successfully published `serde@1.0.1`",
                "",
                &none,
            ))
            .unwrap();
        assert_eq!(
            (g.kind.as_str(), g.key.as_str()),
            ("crates", "crates:serde")
        );
        let g = e
            .classify(&facts("noreply@crates.io", "Token expiry", "", &none))
            .unwrap();
        assert_eq!(g.key, "crates");
    }

    #[test]
    fn npm_scope_collapses_packages() {
        let e = cfg("").engine();
        let none = Headers::new();
        let key = |subj: &str| {
            e.classify(&facts("support@npmjs.com", subj, "", &none))
                .unwrap()
        };
        let a = key("@keelstackhq/hoist-linux-arm64");
        let b = key("[npm] Published @keelstackhq/berth-darwin-x64@0.27.0");
        let c = key("@keelstackhq/bosun");
        assert_eq!(a.key, "npm:@keelstackhq");
        assert_eq!(
            (a.key.as_str(), b.key.as_str()),
            (c.key.as_str(), a.key.as_str())
        );
        assert_eq!(a.title, "npm · @keelstackhq");
        assert_eq!(key("Published left-pad@1.0.0").key, "npm:left-pad");
    }

    #[test]
    fn automated_sender_template_subjects_stack() {
        let e = cfg("").engine();
        let none = Headers::new();
        let g = |from: &str, subj: &str| e.classify(&facts(from, subj, "", &none));
        let a = g(
            "noreply@ci.example.com",
            "Run failed: build #1234 (abc1234)",
        )
        .unwrap();
        let b = g(
            "noreply@ci.example.com",
            "Re: Run failed: build #99 (ffe0912)",
        )
        .unwrap();
        assert_eq!(a.key, b.key);
        assert_eq!(a.kind, "auto");
        assert_eq!(a.title, "Run failed: build …");
        // Another template or sender: another stack.
        let c = g("noreply@ci.example.com", "Deploy ok #5").unwrap();
        assert_ne!(a.key, c.key);
        let d = g("no-reply@other.org", "Run failed: build #1 (abc1234)").unwrap();
        assert_ne!(a.key, d.key);
        // Humans and all-variable subjects stay unstacked.
        assert!(g("friend@home.org", "Run failed: build #1234").is_none());
        assert!(g("noreply@ci.example.com", "#123 4.5.6").is_none());
    }

    #[test]
    fn bulk_per_domain_personal_none() {
        let e = cfg("").engine();
        let hs = h(&[("List-Unsubscribe", "<mailto:u@x>")]);
        let g = e
            .classify(&facts("news@mail.substack.com", "Weekly", "", &hs))
            .unwrap();
        assert_eq!(
            (g.kind.as_str(), g.key.as_str(), g.title.as_str()),
            ("bulk", "domain:substack.com", "substack.com")
        );
        let hs = h(&[("Precedence", "bulk")]);
        let g = e
            .classify(&facts("a@shop.example.co.uk", "Sale", "", &hs))
            .unwrap();
        assert_eq!(g.key, "domain:example.co.uk");
        let none = Headers::new();
        assert_eq!(
            e.classify(&facts("friend@home.org", "Dinner", "", &none)),
            None
        );
        let mut f = facts("x@feed.io", "Digest", "", &none);
        f.bulk_hint = true;
        assert_eq!(e.classify(&f).unwrap().key, "domain:feed.io");
        let off = cfg("[workflow]\ngroup_bulk_by_domain = false\n").engine();
        assert_eq!(
            off.classify(&facts(
                "news@mail.substack.com",
                "W",
                "",
                &h(&[("List-Id", "x")])
            )),
            None
        );
    }

    #[test]
    fn user_rules_first_and_templates() {
        let e = cfg(
            "[[groups]]\nkind = 'jira'\nfrom = '@jira\\.corp\\.com$'\nsubject = '\\[(?P<proj>[A-Z]+)-\\d+\\]'\n\
             key = 'jira:{proj}'\ntitle = 'Jira {proj}'\n\
             [[groups]]\nkind = 'ci'\nheader = 'X-CI-Pipeline'\nheader_regex = '(?P<p>\\w+)'\nkey = 'ci:{p}:{domain}'\n\
             [[groups]]\nkind = 'gh-override'\nfrom = '@github\\.com$'\nkey = 'gh'\n",
        )
        .engine();
        let none = Headers::new();
        let g = e
            .classify(&facts("bot@jira.corp.com", "[ABC-12] Bug", "", &none))
            .unwrap();
        assert_eq!((g.key.as_str(), g.title.as_str()), ("jira:abc", "Jira ABC"));
        let hs = h(&[("X-CI-Pipeline", "deploy")]);
        let g = e.classify(&facts("ci@build.dev", "x", "", &hs)).unwrap();
        assert_eq!(
            (g.kind.as_str(), g.key.as_str()),
            ("ci", "ci:deploy:build.dev")
        );
        // Header absent → rule skipped.
        assert_eq!(e.classify(&facts("ci@build.dev", "x", "", &none)), None);
        let g = e
            .classify(&facts("notifications@github.com", "[a/b] x", "", &none))
            .unwrap();
        assert_eq!(g.key, "gh");
        let no_builtin = cfg("[workflow]\nbuiltin_groups = false\n").engine();
        assert_eq!(
            no_builtin.classify(&facts("notifications@github.com", "[a/b] x", "", &none)),
            None
        );
    }

    #[test]
    fn needs_action_github_only() {
        let e = cfg("").engine();
        let gh = |reason: &str| h(&[("X-GitHub-Reason", reason)]);
        for r in [
            "review_requested",
            "assign",
            "mention",
            "team_mention",
            "security_alert",
        ] {
            assert!(
                e.needs_action(&facts("notifications@github.com", "", "", &gh(r)), None),
                "{r}"
            );
        }
        assert!(!e.needs_action(
            &facts("notifications@github.com", "", "Merged.", &gh("subscribed")),
            None
        ));
        assert!(e.needs_action(
            &facts(
                "notifications@github.com",
                "",
                "@bob requested changes on this pull request.",
                &gh("author")
            ),
            None
        ));
        let none = Headers::new();
        assert!(e.needs_action(
            &facts(
                "notifications@github.com",
                "",
                "@ann requested your review on: #3",
                &none
            ),
            None
        ));
        // Not GitHub: body is ignored.
        assert!(!e.needs_action(&facts("boss@corp.com", "", "review requested", &none), None));
        let custom =
            cfg("[workflow]\nneeds_action_reasons = ['ci_activity']\nneeds_action_body = []\n")
                .engine();
        assert!(custom.needs_action(&facts("n@github.com", "", "", &gh("ci_activity")), None));
        assert!(!custom.needs_action(
            &facts("n@github.com", "", "requested your review", &gh("mention")),
            None
        ));
    }

    #[test]
    fn header_collection_and_domains() {
        let hs = collect_headers([
            ("Received", "from x"),
            ("List-Id", "a\r\n  <b.c>"),
            ("List-Id", "second"),
            ("ARC-Seal", "x"),
            ("X-GitHub-Reason", "mention"),
        ]);
        assert_eq!(hs.get("list-id").map(String::as_str), Some("a <b.c>"));
        assert!(!hs.contains_key("received") && !hs.contains_key("arc-seal"));
        assert_eq!(hs.len(), 2);
        let long = "x".repeat(2000);
        assert_eq!(
            collect_headers([("Subject", long.as_str())])["subject"].len(),
            MAX_HEADER_VALUE
        );
        assert_eq!(
            sender_domain("A@News.Example.COM").as_deref(),
            Some("example.com")
        );
        assert_eq!(sender_domain("a@localhost").as_deref(), Some("localhost"));
        assert_eq!(sender_domain("nobody"), None);
        assert_eq!(
            fill("{a}-{b}", &BTreeMap::from([("a".into(), "1".into())])),
            None
        );
    }
}
