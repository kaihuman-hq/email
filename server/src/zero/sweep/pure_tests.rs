use super::*;

const NOW: i64 = 1_800_000_000;

fn th(id: i64, container: &str, from: &str, ago: i64) -> Th {
    Th {
        id,
        container: container.into(),
        subject: format!("s{id}"),
        at: NOW - ago,
        unread: 1,
        from: from.into(),
        automated: true,
        ..Th::default()
    }
}

fn cx() -> Ctx {
    Ctx {
        now: NOW,
        ..Ctx::default()
    }
}

#[test]
fn delivered_needs_a_positive_word() {
    assert!(delivered("Your parcel was delivered"));
    assert!(delivered("Deine Sendung wurde zugestellt"));
    assert!(!delivered("Your parcel could not be delivered"));
    assert!(!delivered("Undeliverable: order 4"));
    assert!(!delivered("Your order has shipped"));
}

#[test]
fn why_counts_unopened_and_days() {
    assert_eq!(
        why_unopened(4, 5, NOW - 14 * DAY, NOW),
        "4 of 5 unopened · last 14 days"
    );
    assert_eq!(
        why_unopened(1, 1, NOW - 60, NOW),
        "1 of 1 unopened · last 1 day"
    );
}

#[test]
fn life_by_kind() {
    assert_eq!(life(Kind::Code), Some(DAY));
    assert_eq!(life(Kind::Order), Some(30 * DAY));
    assert_eq!(life(Kind::Ci), None);
}

#[test]
fn notice_default_depends_on_answered_sender() {
    let ts = vec![th(1, "needs-answer", "a@shop.example", 60)];
    let b = assemble(&ts, &cx());
    assert_eq!(b[0].suggest.to.as_deref(), Some("feed"));
    let mut c = cx();
    c.wrote.insert("a@shop.example".into());
    let b = assemble(&ts, &c);
    assert_eq!(b[0].suggest.action, Action::Done);
}

#[test]
fn people_only_in_the_todo_batch() {
    let mut p = th(1, "needs-answer", "friend@x.example", 60);
    p.automated = false;
    let mut q = th(2, "done", "friend@x.example", 20 * DAY);
    q.automated = false;
    q.todo = true;
    let mut r = th(3, "feed", "friend@x.example", 10 * DAY);
    r.automated = false;
    let b = assemble(&[p, q, r], &cx());
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].id, "todo:stale");
    assert_eq!(b[0].ids, vec!["2"]);
}

#[test]
fn feed_needs_two_threads_else_rest() {
    let ts = vec![
        th(1, "feed", "a@x.example", 5 * DAY),
        th(2, "feed", "b@x.example", 6 * DAY),
    ];
    let b = assemble(&ts, &cx());
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].id, "rest");
    assert_eq!(b[0].ids, vec!["1", "2"]);
}

#[test]
fn feed_unsub_default_only_without_recent_opens() {
    let mut a = th(1, "feed", "n@x.example", DAY);
    a.unsub = true;
    let b2 = th(2, "feed", "n@x.example", 2 * DAY);
    let b = assemble(&[a.clone(), b2.clone()], &cx());
    assert_eq!(b[0].suggest.action, Action::UnsubDelete);
    let mut read = b2;
    read.unread = 0;
    let b = assemble(&[a, read], &cx());
    assert_eq!(b[0].suggest.action, Action::Done);
    assert!(b[0].alts.iter().any(|x| x.action == Action::UnsubDelete));
}

#[test]
fn shipping_superseded_by_delivered_and_counts_order_desc() {
    let mut old = th(1, "needs-answer", "s@shop.example", 3 * DAY);
    old.kind = Some(Kind::Shipping);
    old.group = Some("shop".into());
    let mut c = cx();
    c.newest.insert(
        "shop".into(),
        Newest {
            id: 2,
            at: NOW - DAY,
            kind: Some(Kind::Shipping),
            subject: "Delivered".into(),
        },
    );
    let n1 = th(3, "needs-answer", "a@y.example", 60);
    let n2 = th(4, "needs-answer", "b@y.example", 60);
    let n3 = th(5, "needs-answer", "b@y.example", 120);
    let b = assemble(&[old, n1, n2, n3], &c);
    let ids: Vec<&str> = b.iter().map(|b| b.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "superseded:shop",
            "notice:from:b@y.example",
            "notice:from:a@y.example"
        ]
    );
}

#[test]
fn swept_threads_are_in_no_batch() {
    // 1, 2 were moved to Feed by a Sweep act: they must not come back as a feed batch or rest.
    let ts = vec![
        th(1, "feed", "n@x.example", 5 * DAY),
        th(2, "feed", "n@x.example", 6 * DAY),
        th(3, "needs-answer", "a@y.example", 60),
    ];
    let mut c = cx();
    c.swept.extend([1, 2]);
    let b = assemble(&ts, &c);
    let ids: Vec<&str> = b.iter().map(|b| b.id.as_str()).collect();
    assert_eq!(ids, vec!["notice:from:a@y.example"]);
}

#[test]
fn newest_passed_run_joins_its_superseded_batch() {
    let mut old = th(1, "needs-answer", "ci@x.example", 3 * DAY);
    old.kind = Some(Kind::Ci);
    old.group = Some("ci:r".into());
    let mut new = th(2, "needs-answer", "ci@x.example", DAY);
    new.kind = Some(Kind::Ci);
    new.group = Some("ci:r".into());
    new.subject = "Run passed".into();
    let mut c = cx();
    c.newest.insert(
        "ci:r".into(),
        Newest {
            id: 2,
            at: NOW - DAY,
            kind: Some(Kind::Ci),
            subject: "Run passed".into(),
        },
    );
    let b = assemble(&[old, new], &c);
    assert_eq!(b.len(), 1, "{b:#?}");
    assert_eq!(b[0].id, "superseded:ci:r");
    assert_eq!(b[0].ids, vec!["2", "1"]);
    assert_eq!(b[0].why, "1 older run · the newest passed");
}
