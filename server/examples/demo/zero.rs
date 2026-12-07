//! Inbox-zero game seed: 30 days (two gaps, one miss, current streak 6).

use email_server::db::{Db, now_unix, zero};

pub fn seed(db: &Db) -> anyhow::Result<()> {
    let today = zero::utc_day(now_unix());
    db.with_conn(|c| {
        for ago in 1..=30 {
            // Days ago: 1-6 zero (streak 6), 7 miss, 8-12 zero, 13-14 away, 15-20 zero,
            // 21 away, 22 miss, 23-30 zero.
            let (visit, open) = match ago {
                1..=6 | 8..=12 | 15..=20 | 23..=30 => (true, 0),
                7 | 22 => (true, 4 + ago % 5),
                _ => (false, 0),
            };
            if visit {
                let day = zero::day_str(today - ago);
                zero::record(c, &day, open + 8, 1)?; // peak
                if open == 0 {
                    zero::record(c, &day, 0, 2)?;
                }
            }
        }
        // `DEMO_ZERO=1`: start at inbox zero (to look at the empty states).
        if std::env::var("DEMO_ZERO").is_ok_and(|v| v == "1") {
            zero::record(c, &zero::day_str(today), 14, 1)?;
            c.execute(
                "UPDATE threads SET container = 'done', needs_action = 0
                 WHERE container IN ('screener','needs-answer') OR needs_action = 1",
                [],
            )?;
        }
        Ok(())
    })?;
    Ok(())
}
