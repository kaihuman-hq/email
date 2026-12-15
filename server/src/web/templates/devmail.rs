//! Heuristic parser for developer notification mail (GitHub, npm, crates.io).
//! Temporary: the backend will provide `group_key` / `needs_action` later.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    GitHub,
    Npm,
    Crates,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::GitHub => "github",
            Source::Npm => "npm",
            Source::Crates => "crates",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pr,
    Issue,
    Ci,
    Release,
    Security,
    Package,
    Account,
    Other,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Pr => "pr",
            Kind::Issue => "issue",
            Kind::Ci => "ci",
            Kind::Release => "release",
            Kind::Security => "security",
            Kind::Package => "package",
            Kind::Account => "account",
            Kind::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Open,
    Merged,
    Closed,
    Failed,
    Passed,
    Info,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Open => "open",
            Status::Merged => "merged",
            Status::Closed => "closed",
            Status::Failed => "failed",
            Status::Passed => "passed",
            Status::Info => "info",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevInfo {
    pub source: Source,
    pub repo: Option<String>,
    pub kind: Kind,
    pub status: Status,
    pub reference: Option<String>,
    pub title: String,
    pub needs: Option<&'static str>,
    pub status_label: Option<&'static str>,
}

fn source_of(from_addr: &str) -> Option<Source> {
    let domain = from_addr.rsplit('@').next()?.trim().to_ascii_lowercase();
    let is = |d: &str| domain == d || domain.ends_with(&format!(".{d}"));
    if is("github.com") {
        Some(Source::GitHub)
    } else if is("npmjs.com") {
        Some(Source::Npm)
    } else if is("crates.io") {
        Some(Source::Crates)
    } else {
        None
    }
}

fn strip_re(s: &str) -> &str {
    let mut s = s.trim();
    while s.len() >= 3 && s.is_char_boundary(3) && s[..3].eq_ignore_ascii_case("re:") {
        s = s[3..].trim_start();
    }
    s
}

/// Split a trailing `(…)` group off `s`.
fn trailing_paren(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_end();
    let inner = s.strip_suffix(')')?;
    let open = inner.rfind('(')?;
    Some((inner[..open].trim_end(), &inner[open + 1..]))
}

fn starts_with_ci(s: &str, p: &str) -> Option<usize> {
    (s.len() >= p.len() && s.is_char_boundary(p.len()) && s[..p.len()].eq_ignore_ascii_case(p))
        .then_some(p.len())
}

fn base(source: Source, title: &str) -> DevInfo {
    DevInfo {
        source,
        repo: None,
        kind: Kind::Other,
        status: Status::Info,
        reference: None,
        title: title.trim().to_string(),
        needs: None,
        status_label: None,
    }
}

fn parse_github(subject: &str, snip: &str) -> DevInfo {
    let subject = strip_re(subject);
    let (repo, rest) = match subject.strip_prefix('[').and_then(|s| s.split_once(']')) {
        Some((r, rest)) if r.contains('/') && !r.contains(' ') => {
            (Some(r.to_string()), rest.trim())
        }
        _ => (None, subject),
    };
    let mut d = base(Source::GitHub, rest);
    d.repo = repo;
    let low = rest.to_ascii_lowercase();

    let ci = [
        ("pr run failed:", Status::Failed),
        ("run failed:", Status::Failed),
        ("run cancelled:", Status::Closed),
        ("run canceled:", Status::Closed),
        ("run succeeded:", Status::Passed),
    ]
    .into_iter()
    .find(|(p, _)| low.starts_with(p));

    if let Some((p, st)) = ci {
        let body = rest[p.len()..].trim();
        let (title, sha) = match trailing_paren(body) {
            Some((t, r)) if !r.is_empty() && r.chars().all(|c| c.is_ascii_hexdigit()) => {
                (t, Some(r.to_string()))
            }
            _ => (body, None),
        };
        d.kind = Kind::Ci;
        d.status = st;
        d.title = title.to_string();
        d.reference = sha;
        d.status_label = Some(match st {
            Status::Failed => "Failed",
            Status::Passed => "Passed",
            _ => "Cancelled",
        });
        if st == Status::Failed {
            d.needs = Some("CI failed");
        }
        return d;
    }

    if low.contains("security alert") || low.contains("dependabot alert") {
        d.kind = Kind::Security;
        d.status = Status::Open;
        d.needs = Some("Security");
        return d;
    }

    if starts_with_ci(rest, "release ").is_some() {
        let after = rest[8..].trim();
        let (tag, name) = match after.split_once(" - ") {
            Some((t, n)) => (t.trim(), n.trim()),
            None => (after, ""),
        };
        d.kind = Kind::Release;
        d.status = Status::Passed;
        d.status_label = Some("Released");
        d.reference = (!tag.is_empty()).then(|| tag.to_string());
        d.title = if name.is_empty() {
            format!("Release {tag}")
        } else {
            name.to_string()
        };
        return d;
    }

    if let Some((title, r)) = trailing_paren(rest) {
        let r_low = r.to_ascii_lowercase();
        let kind = if r_low.starts_with("pr #") {
            Some(Kind::Pr)
        } else if r_low.starts_with("issue #") {
            Some(Kind::Issue)
        } else {
            None
        };
        if let Some(kind) = kind {
            d.kind = kind;
            d.status = Status::Open;
            d.title = title.to_string();
            d.reference = r.find('#').map(|i| r[i..].to_string());
        }
    }

    let s = snip.to_ascii_lowercase();
    if s.contains("merged") {
        d.status = Status::Merged;
        d.status_label = Some("Merged");
    } else if s.contains("closed") {
        d.status = Status::Closed;
        d.status_label = Some("Closed");
    } else if s.contains("approved") {
        d.status_label = Some("Approved");
    }
    d.needs = if s.contains("requested your review") {
        Some("Review requested")
    } else if s.contains("requested changes") {
        Some("Changes requested")
    } else if s.contains("mentioned you") || s.contains("you were mentioned") {
        Some("Mentioned")
    } else if s.contains("assigned you")
        || s.contains("assigned to you")
        || s.contains("you were assigned")
    {
        Some("Assigned")
    } else {
        None
    };
    d
}

/// `pkg@1.2.3` after "published ": (name, version).
fn published(subject: &str) -> Option<(String, String)> {
    let low = subject.to_ascii_lowercase();
    let i = low.find("published ")? + "published ".len();
    let tok = subject[i..].split_whitespace().next()?;
    let (name, ver) = tok.rsplit_once('@')?;
    (!name.is_empty() && !ver.is_empty()).then(|| (name.to_string(), ver.to_string()))
}

fn parse_registry(source: Source, subject: &str, snip: &str) -> DevInfo {
    let subject = strip_re(subject);
    // The stack already names the registry: drop a leading "crates.io: " / "npm: ".
    let subject = ["crates.io: ", "npm: "]
        .iter()
        .find_map(|p| subject.strip_prefix(p))
        .unwrap_or(subject);
    let mut d = base(source, subject);
    let low = format!("{} {}", subject, snip).to_ascii_lowercase();
    let subj_low = subject.to_ascii_lowercase();
    if let (true, Some((name, ver))) = (subj_low.contains("published "), published(subject)) {
        d.kind = Kind::Package;
        d.status = Status::Passed;
        d.status_label = Some("Published");
        d.title = name;
        d.reference = Some(ver);
    } else if low.contains("ownership invitation") || low.contains("invited you") {
        d.kind = Kind::Account;
        d.needs = Some("Invitation");
    } else if low.contains("yanked") {
        d.kind = Kind::Package;
        d.status_label = Some("Yanked");
    } else if low.contains("security advisory")
        || low.contains("vulnerab")
        || low.contains("security alert")
    {
        d.kind = Kind::Security;
        d.status = Status::Open;
        d.needs = Some("Security");
    } else if low.contains("token") || low.contains("2fa") || low.contains("two-factor") {
        d.kind = Kind::Account;
        d.needs = Some("Verify");
    }
    d
}

/// Parse a developer notification; `None` when the sender is not a known source.
pub fn parse(from_addr: &str, subject: &str, snippet: &str) -> Option<DevInfo> {
    let source = source_of(from_addr)?;
    Some(match source {
        Source::GitHub => parse_github(subject, snippet),
        Source::Npm | Source::Crates => parse_registry(source, subject, snippet),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GH: &str = "notifications@github.com";

    #[test]
    fn unknown_sender_is_none() {
        assert!(parse("a@example.com", "[x/y] Hi (PR #1)", "").is_none());
        assert!(parse("a@notgithub.com", "x", "").is_none());
        assert!(parse("a@mail.github.com", "x", "").is_some());
    }

    #[test]
    fn pr_with_cues() {
        let d = parse(
            GH,
            "Re: [acme/api] Add retries (PR #482)",
            "Dana requested your review on this pull request.",
        )
        .unwrap();
        assert_eq!(d.source, Source::GitHub);
        assert_eq!(d.repo.as_deref(), Some("acme/api"));
        assert_eq!((d.kind, d.status), (Kind::Pr, Status::Open));
        assert_eq!(d.reference.as_deref(), Some("#482"));
        assert_eq!(d.title, "Add retries");
        assert_eq!(d.needs, Some("Review requested"));
        assert_eq!(d.status_label, None);
    }

    #[test]
    fn pr_status_cues() {
        let m = parse(GH, "[a/b] T (PR #1)", "Pull request merged by bob").unwrap();
        assert_eq!((m.status, m.status_label), (Status::Merged, Some("Merged")));
        let c = parse(GH, "[a/b] T (PR #1)", "Closed without merging").unwrap();
        assert_eq!(c.status, Status::Closed);
        let a = parse(GH, "[a/b] T (PR #1)", "Eve approved this pull request").unwrap();
        assert_eq!((a.status, a.status_label), (Status::Open, Some("Approved")));
        let r = parse(GH, "[a/b] T (PR #1)", "Eve requested changes on this").unwrap();
        assert_eq!(r.needs, Some("Changes requested"));
    }

    #[test]
    fn issue_needs() {
        let d = parse(
            GH,
            "[a/b] Crash (Issue #45)",
            "Bob mentioned you in a comment",
        )
        .unwrap();
        assert_eq!((d.kind, d.reference.as_deref()), (Kind::Issue, Some("#45")));
        assert_eq!(d.needs, Some("Mentioned"));
        let d = parse(GH, "[a/b] Crash (Issue #45)", "Bob assigned you to this").unwrap();
        assert_eq!(d.needs, Some("Assigned"));
        let d = parse(GH, "[a/b] Crash (Issue #45)", "just a comment").unwrap();
        assert_eq!(d.needs, None);
    }

    #[test]
    fn ci_runs() {
        let d = parse(GH, "[acme/api] Run failed: CI - main (a1b2c3d)", "").unwrap();
        assert_eq!((d.kind, d.status), (Kind::Ci, Status::Failed));
        assert_eq!(d.reference.as_deref(), Some("a1b2c3d"));
        assert_eq!(d.title, "CI - main");
        assert_eq!(d.needs, Some("CI failed"));
        assert_eq!(d.status_label, Some("Failed"));
        let d = parse(GH, "[a/b] PR run failed: CI - fix (ffff000)", "").unwrap();
        assert_eq!(d.status, Status::Failed);
        let d = parse(GH, "[a/b] Run succeeded: CI - main (abc1234)", "").unwrap();
        assert_eq!((d.status, d.needs), (Status::Passed, None));
        let d = parse(GH, "[a/b] Run cancelled: CI - main (abc1234)", "").unwrap();
        assert_eq!((d.status, d.needs), (Status::Closed, None));
    }

    #[test]
    fn release_and_security() {
        let d = parse(GH, "[acme/api] Release v1.2.0 - Faster things", "").unwrap();
        assert_eq!(d.kind, Kind::Release);
        assert_eq!(d.reference.as_deref(), Some("v1.2.0"));
        assert_eq!(d.title, "Faster things");
        let d = parse(GH, "[acme/api] Security alert: lodash", "").unwrap();
        assert_eq!((d.kind, d.needs), (Kind::Security, Some("Security")));
        let d = parse(GH, "[acme/api] Dependabot alert: foo", "").unwrap();
        assert_eq!(d.kind, Kind::Security);
    }

    #[test]
    fn github_without_repo_or_pattern() {
        let d = parse(GH, "Your password changed", "").unwrap();
        assert_eq!(
            (d.repo, d.kind, d.title.as_str()),
            (None, Kind::Other, "Your password changed")
        );
    }

    #[test]
    fn npm_mail() {
        let a = "support@npmjs.com";
        let d = parse(a, "Successfully published @acme/ui@2.0.1", "").unwrap();
        assert_eq!((d.kind, d.status), (Kind::Package, Status::Passed));
        assert_eq!(d.title, "@acme/ui");
        assert_eq!(d.reference.as_deref(), Some("2.0.1"));
        assert_eq!(d.status_label, Some("Published"));
        let d = parse(a, "Security advisory for left-pad", "").unwrap();
        assert_eq!(d.needs, Some("Security"));
        let d = parse(a, "A new access token was created", "").unwrap();
        assert_eq!((d.kind, d.needs), (Kind::Account, Some("Verify")));
        let d = parse(a, "Enable 2FA on your account", "").unwrap();
        assert_eq!(d.needs, Some("Verify"));
    }

    #[test]
    fn crates_mail() {
        let a = "no-reply@crates.io";
        let d = parse(a, "crates.io: Successfully published foo@0.3.0", "").unwrap();
        assert_eq!(d.source, Source::Crates);
        assert_eq!(
            (d.title.as_str(), d.reference.as_deref()),
            ("foo", Some("0.3.0"))
        );
        let d = parse(a, "crates.io: Ownership invitation for foo", "").unwrap();
        assert_eq!(d.title, "Ownership invitation for foo");
        assert_eq!(d.needs, Some("Invitation"));
        let d = parse(a, "crates.io: foo@0.1.0 was yanked", "").unwrap();
        assert_eq!((d.status, d.needs), (Status::Info, None));
    }

    #[test]
    fn status_strings() {
        assert_eq!(Status::Failed.as_str(), "failed");
        assert_eq!(Status::Info.as_str(), "info");
    }
}
