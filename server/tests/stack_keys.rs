//! Stack key changes: npm scope stacks, old per-package stack rules migrate.

use email_server::db::smart_rules;
use email_server::db::{Container, Db};

#[test]
fn old_npm_package_stack_rules_move_to_the_scope_key() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        smart_rules::upsert_stack_rule(c, "npm:@org/a", "Stack: a", Container::Feed).unwrap();
        smart_rules::upsert_stack_rule(c, "npm:@org/b", "Stack: b", Container::Feed).unwrap();
        smart_rules::upsert_stack_rule(c, "npm:left-pad", "Stack: lp", Container::Feed).unwrap();
        let n = smart_rules::migrate_stack_keys(c).unwrap();
        // One rule per scope: the first is rewritten, its twin dropped.
        assert_eq!(n, 2);
        assert!(
            smart_rules::find_stack_rule(c, "npm:@org")
                .unwrap()
                .is_some()
        );
        assert!(
            smart_rules::find_stack_rule(c, "npm:@org/a")
                .unwrap()
                .is_none()
        );
        assert!(
            smart_rules::find_stack_rule(c, "npm:left-pad")
                .unwrap()
                .is_some()
        );
        assert_eq!(smart_rules::migrate_stack_keys(c).unwrap(), 0);
        Ok(())
    })
    .unwrap();
}

/// C4: GitHub trust needs a `From` at exactly `github.com`; a forged `List-ID` or
/// `X-GitHub-Reason` from any other domain gets no GitHub stack, no Dev label and no
/// needs-action.
#[test]
fn forged_github_list_id_from_another_domain_is_not_github() {
    use email_server::config::Config;
    use email_server::workflow::{Engine, Facts, Headers};

    let cfg = Config::from_toml_str("[gmail]\nusername = 'me@gmail.com'\n").unwrap();
    let engine = Engine::from_config(&cfg).unwrap();
    let mut hs = Headers::new();
    hs.insert(
        "list-id".into(),
        "kaihuman-hq/email <email.kaihuman-hq.github.com>".into(),
    );
    hs.insert("x-github-reason".into(), "review_requested".into());
    for from in [
        "notifications@evil.example",
        "notifications@github.com.evil.example",
        "notifications@evilgithub.com",
        "notifications@sub.github.com",
    ] {
        let f = Facts {
            from_addr: from,
            subject: "[kaihuman-hq/email] Please review (#1)",
            body: "",
            headers: &hs,
            bulk_hint: false,
        };
        let g = engine.classify(&f);
        assert!(
            g.as_ref().is_none_or(|g| g.kind != "github"),
            "{from}: {g:?}"
        );
        assert!(!engine.is_dev(&f, g.as_ref()), "{from}: dev");
        assert!(!engine.needs_action(&f, g.as_ref()), "{from}: needs action");
    }
    // The genuine sender still stacks per repo and needs action.
    let f = Facts {
        from_addr: "notifications@github.com",
        subject: "[kaihuman-hq/email] Please review (#1)",
        body: "",
        headers: &hs,
        bulk_hint: false,
    };
    let g = engine.classify(&f).unwrap();
    assert_eq!(g.key, "github:kaihuman-hq/email");
    assert!(engine.is_dev(&f, Some(&g)));
    assert!(engine.needs_action(&f, Some(&g)));
}
