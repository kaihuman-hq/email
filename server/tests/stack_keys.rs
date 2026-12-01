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
