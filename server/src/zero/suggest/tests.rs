use super::*;

const NOW: i64 = 100 * 86_400;

fn st(key: &str) -> Stats {
    Stats {
        key: key.into(),
        name: "Stripe".into(),
        first_at: NOW - 13 * 86_400,
        last_at: NOW,
        ..Default::default()
    }
}

fn ids(s: &Suggestion) -> Vec<(&str, Option<i64>, Option<&str>)> {
    s.actions
        .iter()
        .map(|a| (a.id.as_str(), a.days, a.to.as_deref()))
        .collect()
}

#[test]
fn deleted_mostly_unopened_offers_delete() {
    let mut s = st("from:noreply@stripe.com");
    s.deleted = 5;
    s.deleted_unopened = 4;
    let g = score(&s, NOW).unwrap();
    assert_eq!(
        g.text,
        "You deleted 5 from Stripe, 4 unopened. Always delete?"
    );
    assert_eq!(
        ids(&g),
        [("delete", None, None), ("delete_after", Some(7), None)]
    );
    assert_eq!(
        g.evidence,
        Evidence {
            n: 5,
            unopened: 4,
            days: 14
        }
    );
    s.deleted = 2;
    s.deleted_unopened = 2;
    assert_eq!(score(&s, NOW), None);
}

#[test]
fn deleted_after_reading_offers_delete_after_the_median_preset() {
    let mut s = st("from:a@bitpanda.example");
    s.deleted = 4;
    s.deleted_unopened = 1;
    s.delete_age_median = 3 * 86_400;
    let g = score(&s, NOW).unwrap();
    assert_eq!(ids(&g), [("delete_after", Some(7), None)]);
    assert_eq!(g.text, "Delete Stripe mail after 7 days?");
    s.delete_age_median = 3600;
    assert_eq!(score(&s, NOW).unwrap().actions[0].days, Some(1));
    s.delete_age_median = 20 * 86_400;
    assert_eq!(score(&s, NOW).unwrap().actions[0].days, Some(30));
    s.delete_age_median = 90 * 86_400;
    assert_eq!(score(&s, NOW).unwrap().actions[0].days, Some(30));
}

#[test]
fn done_unopened_offers_archive() {
    let mut s = st("list:digest.dev.example");
    s.done = 6;
    s.done_unopened = 5;
    let g = score(&s, NOW).unwrap();
    assert_eq!(ids(&g), [("archive", None, None)]);
    assert!(g.text.contains("straight to Done"), "{}", g.text);
    // Below 80 % unopened.
    s.done = 7;
    assert_eq!(score(&s, NOW), None);
    s.done = 4;
    s.done_unopened = 4;
    assert_eq!(score(&s, NOW), None);
}

#[test]
fn done_after_reading_from_needs_answer_offers_records() {
    let mut s = st("from:shop@mediamarkt.example");
    s.done = 5;
    s.done_from_needs = 5;
    let g = score(&s, NOW).unwrap();
    assert_eq!(ids(&g), [("move", None, Some("paper-trail"))]);
    assert_eq!(g.text, "Send Stripe to Records?");
    s.done_from_needs = 4;
    assert_eq!(score(&s, NOW), None);
}

#[test]
fn answered_senders_and_existing_rules_get_nothing() {
    let mut s = st("from:a@b.example");
    s.deleted = 9;
    s.deleted_unopened = 9;
    s.answered = true;
    assert_eq!(score(&s, NOW), None);
    s.answered = false;
    s.has_rule = true;
    assert_eq!(score(&s, NOW), None);
}

#[test]
fn human_senders_only_get_move() {
    let mut s = st("from:ann@b.example");
    s.human = true;
    s.deleted = 9;
    s.deleted_unopened = 9;
    s.done = 9;
    s.done_unopened = 9;
    assert_eq!(score(&s, NOW), None);
    s.done_from_needs = 5;
    assert_eq!(score(&s, NOW).unwrap().actions[0].id, "move");
}

#[test]
fn sensitive_senders_need_double_counts() {
    let mut s = st("from:bank@b.example");
    s.sensitive = true;
    s.deleted = 5;
    s.deleted_unopened = 5;
    assert_eq!(score(&s, NOW), None);
    s.deleted = 6;
    s.deleted_unopened = 6;
    assert_eq!(score(&s, NOW).unwrap().actions[0].id, "delete");
    let mut d = st("from:bank@b.example");
    d.sensitive = true;
    d.done = 9;
    d.done_unopened = 9;
    assert_eq!(score(&d, NOW), None);
    d.done = 10;
    d.done_unopened = 10;
    assert_eq!(score(&d, NOW).unwrap().actions[0].id, "archive");
    let mut m = st("from:bank@b.example");
    m.sensitive = true;
    m.done_from_needs = 9;
    assert_eq!(score(&m, NOW), None);
    m.done_from_needs = 10;
    assert!(score(&m, NOW).is_some());
}

#[test]
fn rule_per_key_kind() {
    use crate::workflow::smart::{Action, Field, Op};
    let c = rule_condition("from:A@B.example").unwrap();
    assert_eq!(
        (c.field, c.op, c.value.as_str()),
        (Field::From, Op::Equals, "a@b.example")
    );
    let c = rule_condition("stack:gh:acme/app").unwrap();
    assert_eq!(
        (c.field, c.op, c.value.as_str()),
        (Field::GroupKey, Op::Equals, "gh:acme/app")
    );
    let c = rule_condition("list:<digest.dev.example>").unwrap();
    assert_eq!(
        (c.field, c.op, c.value.as_str()),
        (Field::ListId, Op::Contains, "digest.dev.example")
    );
    let c = rule_condition("domain:stripe.com").unwrap();
    assert_eq!(
        (c.field, c.op, c.value.as_str()),
        (Field::From, Op::EndsWith, "@stripe.com")
    );
    assert!(rule_condition("thread:1").is_none());
    let r = rule_input("from:a@b.example", "B", "delete_after", Some(14), None).unwrap();
    assert_eq!(r.actions, vec![Action::DeleteAfter { days: 14 }]);
    let r = rule_input("from:a@b.example", "B", "move", None, None).unwrap();
    assert_eq!(
        r.actions,
        vec![Action::Move {
            container: crate::db::Container::PaperTrail
        }]
    );
    assert!(rule_input("from:a@b.example", "B", "delete_after", Some(0), None).is_err());
    assert!(rule_input("from:a@b.example", "B", "nope", None, None).is_err());
    assert!(crate::workflow::smart::validate(&r.conditions, &r.actions).is_ok());
}
