use super::*;
use crate::db::Db;
use crate::db::threads::{NewMessage, upsert_message};
use crate::zero::suggest::Stats;

const DAY: i64 = 86_400;
const NOW: i64 = 1_000 * DAY;

fn me() -> Vec<String> {
    vec!["me@example.com".into()]
}

fn put(c: &mut Connection, thr: i64, from: &str, list: Option<&str>, at: i64, read: bool) {
    let mut headers = Headers::new();
    if let Some(l) = list {
        headers.insert("list-id".into(), format!("News <{l}>"));
    }
    let m = NewMessage {
        gm_msgid: thr * 10,
        gm_thrid: thr,
        imap_uid: thr as u32,
        message_id_header: format!("<{thr}@t>"),
        from_addr: from.into(),
        from_name: "Shop".into(),
        to_addrs: vec!["me@example.com".into()],
        subject: "Order".into(),
        received_at: at,
        is_read: read,
        headers,
        ..Default::default()
    };
    upsert_message(c, &m, Container::NeedsAnswer).unwrap();
}

fn rows(c: &Connection) -> Vec<(i64, String, String, bool, i64, String, bool)> {
    let mut s = c
        .prepare(
            "SELECT gm_thrid, action, container, opened, age_secs, via, human FROM triage_log
             ORDER BY id",
        )
        .unwrap();
    s.query_map([], |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
            r.get(6)?,
        ))
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

#[test]
fn record_move_logs_facts_and_undo_drops_the_row() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        put(
            c,
            1,
            "noreply@shop.example",
            Some("news.shop.example"),
            NOW - 3600,
            false,
        );
        put(c, 2, "ann@people.example", None, NOW - 7200, true);
        record_move(c, 1, Container::Done, "key", &me(), NOW)?;
        record_move(c, 2, Container::Feed, "api", &me(), NOW)?;
        // Same container: nothing.
        record_move(c, 2, Container::NeedsAnswer, "key", &me(), NOW)?;
        assert_eq!(
            rows(c),
            vec![
                (
                    1,
                    "done".into(),
                    "needs-answer".into(),
                    false,
                    3600,
                    "key".into(),
                    false
                ),
                (
                    2,
                    "move:feed".into(),
                    "needs-answer".into(),
                    true,
                    7200,
                    "api".into(),
                    true
                ),
            ]
        );
        let list: String = c.query_row(
            "SELECT list_id FROM triage_log WHERE gm_thrid = 1",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(list, "news.shop.example");
        // Undo: thread 1 goes back to Needs answer within the window.
        crate::db::threads::set_container(c, 1, Container::Done)?;
        record_move(c, 1, Container::NeedsAnswer, "api", &me(), NOW + 5)?;
        assert_eq!(rows(c).len(), 1);
        Ok(())
    })
    .unwrap();
}

#[test]
fn own_mail_is_not_logged_and_trash_undo_forgets() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        put(c, 1, "me@example.com", None, NOW, false);
        assert!(!record(c, 1, "done", "key", &me(), NOW)?);
        put(c, 2, "noreply@shop.example", None, NOW, false);
        assert!(trash(c, 2, "key", &me())?);
        assert!(trash(c, 2, "key", &me())?, "already trashed: no second row");
        assert_eq!(rows(c).len(), 1);
        crate::db::trash::untrash(c, 2)?;
        assert_eq!(rows(c).len(), 0);
        Ok(())
    })
    .unwrap();
}

#[test]
fn stats_per_key_skip_automation_and_old_rows() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        for t in 1..=6 {
            put(
                c,
                t,
                "noreply@shop.example",
                Some("news.shop.example"),
                NOW,
                t > 5,
            );
        }
        put(c, 7, "x@gmail.com", None, NOW, false);
        for t in 1..=6 {
            record_move(c, t, Container::Done, "key", &me(), NOW)?;
        }
        record_move(c, 7, Container::Done, "rule", &me(), NOW)?;
        // An old row outside the window.
        c.execute(
            "UPDATE triage_log SET at = ?1 WHERE gm_thrid = 6",
            [NOW - (WINDOW_DAYS + 1) * DAY],
        )?;
        let mut all = stats(c, NOW, &me())?;
        all.sort_by(|a, b| a.key.cmp(&b.key));
        let keys: Vec<&str> = all.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "domain:shop.example",
                "from:noreply@shop.example",
                "list:news.shop.example"
            ]
        );
        let f = &all[1];
        assert_eq!(
            (f.done, f.done_unopened, f.human, f.answered),
            (5, 5, false, false)
        );
        assert_eq!(f.name, "Shop");
        assert!(crate::zero::suggest::score(f, NOW).is_some());
        Ok(())
    })
    .unwrap();
}

#[test]
fn guards_answered_sensitive_and_rule() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        put(c, 1, "noreply@shop.example", None, NOW, false);
        record(c, 1, "delete", "key", &me(), NOW)?;
        let get = |c: &Connection| -> DbResult<Stats> {
            Ok(stats(c, NOW, &me())?
                .into_iter()
                .find(|s| s.key == "from:noreply@shop.example")
                .unwrap())
        };
        let s = get(c)?;
        assert!(!s.answered && !s.sensitive && !s.has_rule);
        crate::db::categories::set(
            c,
            &["noreply@shop.example".to_string()],
            crate::db::categories::Category::Finance,
        )?;
        assert!(get(c)?.sensitive);
        // I wrote to them.
        let m = NewMessage {
            gm_msgid: 99,
            gm_thrid: 9,
            imap_uid: 99,
            message_id_header: "<99@t>".into(),
            from_addr: "me@example.com".into(),
            to_addrs: vec!["noreply@shop.example".into()],
            received_at: NOW,
            ..Default::default()
        };
        upsert_message(c, &m, Container::Done)?;
        assert!(get(c)?.answered);
        let r = crate::zero::suggest::rule_input(
            "from:noreply@shop.example",
            "Shop",
            "archive",
            None,
            None,
        )
        .unwrap();
        crate::db::smart_rules::create(c, &r).unwrap();
        assert!(get(c)?.has_rule);
        Ok(())
    })
    .unwrap();
}

#[test]
fn dismiss_twice_silences_for_good() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        assert!(!silenced(c, "from:a@b", NOW)?);
        assert_eq!(dismiss(c, "from:a@b", NOW)?, NOW + DISMISS_SECS);
        assert!(silenced(c, "from:a@b", NOW + DISMISS_SECS - 1)?);
        assert!(!silenced(c, "from:a@b", NOW + DISMISS_SECS)?);
        assert_eq!(dismiss(c, "from:a@b", NOW + DISMISS_SECS)?, i64::MAX);
        assert!(silenced(c, "from:a@b", NOW + 10_000 * DAY)?);
        Ok(())
    })
    .unwrap();
}

#[test]
fn prune_caps_age_and_rows() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        for (i, at) in [NOW - (KEEP_DAYS + 1) * DAY, NOW].into_iter().enumerate() {
            c.execute(
                "INSERT INTO triage_log (at, gm_thrid, from_addr, domain, action, container,
                     opened, age_secs, via)
                 VALUES (?1, ?2, 'a@b', 'b', 'done', 'feed', 0, 0, 'key')",
                params![at, i as i64],
            )?;
        }
        assert_eq!(prune(c, NOW)?, 1);
        assert_eq!(rows(c).len(), 1);
        Ok(())
    })
    .unwrap();
}

#[test]
fn after_action_fires_once_when_the_bar_is_crossed_and_caps_per_day() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        let at = |t: i64| NOW + t;
        for t in 1..=20 {
            put(
                c,
                t,
                &format!("noreply@s{}.example", t / 6),
                None,
                NOW,
                false,
            );
        }
        let mut fired = Vec::new();
        for t in 1..=20 {
            record_move(c, t, Container::Done, "key", &me(), at(t))?;
            if crate::zero::suggest::after_action(c, t, at(t), &me())?.is_some() {
                fired.push(t);
            }
        }
        // Senders s0 (1-5), s1 (6-11), s2 (12-17), s3 (18-20): the 5th Done of each fires,
        // at most three a day.
        assert_eq!(fired, vec![5, 10, 16]);
        Ok(())
    })
    .unwrap();
}
