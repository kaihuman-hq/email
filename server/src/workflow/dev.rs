//! Dev mail: which senders count as developer notifications and how they stack.
//!
//! One table of services drives both detection (sender regex) and stacking (a key per
//! project when the subject / headers name one, else per service). GitHub, npm and
//! crates.io come from the built-in group rules in `workflow/mod.rs`.

use crate::config::GroupRule;

/// Group kinds that are always dev (the built-in github / npm / crates rules).
pub const BASE_KINDS: [&str; 3] = ["github", "npm", "crates"];

/// Kind of the stack made for `[dev] extra_senders` mail (per sender domain).
pub const EXTRA_KIND: &str = "dev";

struct Service {
    kind: &'static str,
    title: &'static str,
    /// Regex on the sender address.
    from: &'static str,
    /// Subject regex with a `proj` capture: one stack per project.
    project: Option<&'static str>,
    /// Subject regex the mail must match (else it is not dev mail).
    gate: Option<&'static str>,
}

const fn svc(
    kind: &'static str,
    title: &'static str,
    from: &'static str,
    project: Option<&'static str>,
    gate: Option<&'static str>,
) -> Service {
    Service {
        kind,
        title,
        from,
        project,
        gate,
    }
}

const OWNER_REPO: &str = r"(?P<proj>[\w.-]+/[\w.-]+)";

const SERVICES: &[Service] = &[
    svc(
        "circleci",
        "CircleCI",
        r"@([\w-]+\.)*circleci\.com$",
        Some(OWNER_REPO),
        None,
    ),
    svc(
        "travis",
        "Travis CI",
        r"@travis-ci\.(com|org)$",
        Some(OWNER_REPO),
        None,
    ),
    svc(
        "buildkite",
        "Buildkite",
        r"@([\w-]+\.)*buildkite\.com$",
        None,
        None,
    ),
    svc(
        "renovate",
        "Renovate",
        r"(^renovate|@renovatebot\.com$|@mend\.io$)",
        None,
        None,
    ),
    svc(
        "dependabot",
        "Dependabot",
        r"(^dependabot|@dependabot\.com$)",
        None,
        None,
    ),
    svc(
        "vercel",
        "Vercel",
        r"@([\w-]+\.)*vercel\.com$",
        Some(r"deployment\s+(?:on|for)\s+(?P<proj>[\w.-]+(?:/[\w.-]+)?)"),
        None,
    ),
    svc(
        "fly",
        "Fly.io",
        r"@([\w-]+\.)*fly\.io$",
        Some(r"\bapp\s+['\x22`\u{2018}]?(?P<proj>[a-z0-9][a-z0-9-]*)"),
        None,
    ),
    // Cloudflare sends plenty of non-dev mail: only build / deploy notices count.
    svc(
        "cloudflare",
        "Cloudflare",
        r"@([\w-]+\.)*cloudflare\.com$",
        Some(r"(?:build|deploy)\w*\b.*?\b(?:project|worker)\s+['\x22`]?(?P<proj>[\w-]+)"),
        Some(r"\b(?:build|deploy)"),
    ),
    svc(
        "netlify",
        "Netlify",
        r"@([\w-]+\.)*netlify\.com$",
        Some(r"\bfor\s+(?P<proj>[\w.-]+?)\s*:"),
        None,
    ),
    svc(
        "docsrs",
        "docs.rs",
        r"@docs\.rs$",
        Some(r"(?P<proj>[a-z0-9][\w-]*)[ @-]\d+\.\d+"),
        None,
    ),
    svc(
        "sentry",
        "Sentry",
        r"@([\w-]+\.)*(sentry\.io|getsentry\.com)$",
        Some(r"^\[(?P<proj>[^\]]+)\]"),
        None,
    ),
    svc(
        "codecov",
        "Codecov",
        r"@([\w-]+\.)*codecov\.io$",
        None,
        None,
    ),
    svc(
        "sonarcloud",
        "SonarCloud",
        r"@([\w-]+\.)*sonarcloud\.io$",
        None,
        None,
    ),
    svc("snyk", "Snyk", r"@([\w-]+\.)*snyk\.io$", None, None),
    svc(
        "readthedocs",
        "Read the Docs",
        r"@readthedocs\.(org|com)$",
        None,
        None,
    ),
    svc("render", "Render", r"@([\w-]+\.)*render\.com$", None, None),
    svc(
        "railway",
        "Railway",
        r"@([\w-]+\.)*railway\.app$",
        None,
        None,
    ),
    svc("heroku", "Heroku", r"@([\w-]+\.)*heroku\.com$", None, None),
];

fn rule(kind: &str, key: &str, title: &str) -> GroupRule {
    GroupRule {
        kind: kind.into(),
        key: key.into(),
        title: Some(title.into()),
        dev: true,
        ..GroupRule::default()
    }
}

/// Built-in dev group rules (after the github / npm / crates ones): GitLab by header,
/// then every service: per project when the subject names one, else per service.
pub fn builtin_rules() -> Vec<GroupRule> {
    let mut out = vec![
        GroupRule {
            header: Some("x-gitlab-project-path".into()),
            header_regex: Some(r"(?P<proj>[\w./-]+)".into()),
            ..rule("gitlab", "gitlab:{proj}", "GitLab \u{b7} {proj}")
        },
        GroupRule {
            header: Some("x-gitlab-project".into()),
            ..rule("gitlab", "gitlab", "GitLab")
        },
        GroupRule {
            from: Some(r"@([\w-]+\.)*gitlab\.com$".into()),
            ..rule("gitlab", "gitlab", "GitLab")
        },
    ];
    for s in SERVICES {
        if let Some(p) = s.project {
            out.push(GroupRule {
                from: Some(s.from.into()),
                subject: Some(p.into()),
                ..rule(
                    s.kind,
                    &format!("{}:{{proj}}", s.kind),
                    &format!("{} \u{b7} {{proj}}", s.title),
                )
            });
        }
        out.push(GroupRule {
            from: Some(s.from.into()),
            subject: s.gate.map(String::from),
            ..rule(s.kind, s.kind, s.title)
        });
    }
    out
}

/// Kinds of [`builtin_rules`] plus the always-dev base kinds and [`EXTRA_KIND`].
pub fn builtin_kinds() -> Vec<String> {
    BASE_KINDS
        .iter()
        .copied()
        .chain(["gitlab", EXTRA_KIND])
        .chain(SERVICES.iter().map(|s| s.kind))
        .map(String::from)
        .collect()
}

/// `pattern` (lowercase, `*` = any run) against `text` (lowercase).
fn glob(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let Some(mut rest) = text.strip_prefix(parts[0]) else {
        return false;
    };
    let last = parts[parts.len() - 1];
    for p in &parts[1..parts.len() - 1] {
        match rest.find(p) {
            Some(i) => rest = &rest[i + p.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// Does `[dev] extra_senders` pattern match the sender address? Patterns with `@` are
/// globs on the whole address; a bare domain also matches its subdomains.
pub fn sender_matches(pattern: &str, addr: &str) -> bool {
    let (p, a) = (
        pattern.trim().to_ascii_lowercase(),
        addr.trim().to_ascii_lowercase(),
    );
    if p.is_empty() {
        return false;
    }
    if p.contains('@') {
        return glob(&p, &a);
    }
    let Some((_, domain)) = a.rsplit_once('@') else {
        return false;
    };
    glob(&p, domain) || (!p.contains('*') && domain.ends_with(&format!(".{p}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::workflow::{Facts, Headers, collect_headers};

    fn cfg(extra: &str) -> Config {
        Config::from_toml_str(&format!("[gmail]\nusername = \"me@gmail.com\"\n{extra}")).unwrap()
    }

    fn check(c: &Config, from: &str, subject: &str, hs: &[(&str, &str)]) -> (bool, Option<String>) {
        let headers: Headers = collect_headers(hs.iter().copied());
        let f = Facts {
            from_addr: from,
            subject,
            body: "",
            headers: &headers,
            bulk_hint: false,
        };
        let e = c.engine();
        let g = e.classify(&f);
        (e.is_dev(&f, g.as_ref()), g.map(|g| g.key))
    }

    #[test]
    fn glob_patterns() {
        assert!(sender_matches("*@ci.example.com", "Build@CI.example.com"));
        assert!(!sender_matches("*@ci.example.com", "a@x.ci.example.com"));
        assert!(sender_matches("example.org", "a@example.org"));
        assert!(sender_matches("example.org", "a@mail.example.org"));
        assert!(!sender_matches("example.org", "a@notexample.org"));
        assert!(sender_matches("bot@x.io", "BOT@x.io"));
        assert!(sender_matches("*.example.org", "a@ci.example.org"));
    }

    #[test]
    fn builtin_services_are_dev_and_stack_per_project() {
        let c = cfg("");
        let (dev, key) = check(
            &c,
            "builds@circleci.com",
            "Failed: acme/api #12 (main)",
            &[],
        );
        assert!(dev);
        assert_eq!(key.as_deref(), Some("circleci:acme/api"));
        let (dev, key) = check(
            &c,
            "noreply@gitlab.com",
            "Pipeline failed",
            &[("X-GitLab-Project-Path", "grp/proj")],
        );
        assert!(dev);
        assert_eq!(key.as_deref(), Some("gitlab:grp/proj"));
        let (_, key) = check(&c, "noreply@gitlab.com", "Hello", &[]);
        assert_eq!(key.as_deref(), Some("gitlab"));
        let (dev, key) = check(
            &c,
            "ci@vercel.com",
            "Failed production deployment on acme/web",
            &[],
        );
        assert!(dev);
        assert_eq!(key.as_deref(), Some("vercel:acme/web"));
        let (dev, key) = check(&c, "x@sentry.io", "[api-prod] TypeError: x", &[]);
        assert!(dev);
        assert_eq!(key.as_deref(), Some("sentry:api-prod"));
        for (from, subj) in [
            ("a@docs.rs", "Build failed"),
            ("a@fly.io", "Your app 'foo' crashed"),
            ("a@netlify.com", "Deploy failed for site: x"),
            ("renovate@renovatebot.com", "Update"),
            ("a@travis-ci.com", "Fixed"),
            ("a@buildkite.com", "Build #1 passed"),
        ] {
            assert!(check(&c, from, subj, &[]).0, "{from}");
        }
    }

    #[test]
    fn cloudflare_only_deploy_and_build_mail() {
        let c = cfg("");
        let (dev, key) = check(
            &c,
            "noreply@notify.cloudflare.com",
            "Deployment failed for Pages project site-x",
            &[],
        );
        assert!(dev);
        assert_eq!(key.as_deref(), Some("cloudflare:site-x"));
        assert!(check(&c, "a@cloudflare.com", "Your build finished", &[]).0);
        assert!(!check(&c, "a@cloudflare.com", "Invoice for November", &[]).0);
    }

    #[test]
    fn github_npm_crates_and_personal() {
        let c = cfg("");
        assert!(check(&c, "notifications@github.com", "[o/r] x (#1)", &[]).0);
        assert!(check(&c, "support@npmjs.com", "Published a@1.0.0", &[]).0);
        assert!(check(&c, "noreply@crates.io", "Published a@1.0.0", &[]).0);
        assert!(!check(&c, "friend@home.org", "Dinner", &[]).0);
        assert!(!check(&c, "news@mail.substack.com", "Weekly", &[("List-Id", "x")]).0);
    }

    #[test]
    fn config_extra_senders_group_opt_in_and_disable() {
        let c = cfg("[dev]\nextra_senders = ['*@ci.example.com', 'example.org']\n");
        assert_eq!(c.dev.label, "Dev");
        let (dev, key) = check(&c, "bot@ci.example.com", "Build 4", &[]);
        assert!(dev);
        assert_eq!(key.as_deref(), Some("dev:example.com"));
        assert!(check(&c, "x@example.org", "hi", &[("List-Id", "l")]).0);
        assert!(!check(&c, "x@other.com", "hi", &[]).0);
        let c = cfg(
            "[[groups]]\nkind = 'jira'\nfrom = '@jira\\.corp\\.com$'\nkey = 'jira'\ndev = true\n",
        );
        assert!(check(&c, "a@jira.corp.com", "x", &[]).0);
        let c = cfg("[dev]\nenabled = false\nlabel = 'Code'\n");
        assert_eq!(c.dev.label, "Code");
        let (dev, key) = check(&c, "builds@circleci.com", "Failed: acme/api #12", &[]);
        assert!(!dev);
        // No dev stack; the generic template stack (kind `auto`) may still apply.
        assert!(key.is_none_or(|k| k.starts_with("tpl:")));
        assert!(!check(&c, "notifications@github.com", "[o/r] x", &[]).0);
        let bad = "[gmail]\nusername='a@b.c'\n[dev]\nlabel = '\\\\Inbox'\n";
        assert!(Config::from_toml_str(bad).is_err());
        assert!(Config::from_toml_str("[gmail]\nusername='a@b.c'\n[dev]\nnope = 1\n").is_err());
    }
}
