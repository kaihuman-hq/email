//! Inbox-zero game (docs/plans/v16-plan.md): per local day visits, peak open count and the
//! first time the inbox hit zero. Streak = consecutive visited days that reached zero; days
//! without a row are skipped, a visited day without zero ends it.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::DbResult;
use super::push::{kv_get, kv_set};

pub const PREF_KEY: &str = "zero_game";

/// Days since 1970-01-01 of `YYYY-MM-DD` (None when malformed).
pub fn day_num(day: &str) -> Option<i64> {
    let b = day.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y: i64 = day.get(0..4)?.parse().ok()?;
    let m: i64 = day.get(5..7)?.parse().ok()?;
    let d: i64 = day.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// `YYYY-MM-DD` of a day number.
pub fn day_str(n: i64) -> String {
    let z = n + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// UTC day number of a Unix time.
pub fn utc_day(now: i64) -> i64 {
    now.div_euclid(86_400)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Day {
    pub day: String,
    pub visits: i64,
    pub peak: i64,
    pub zero_at: Option<i64>,
    pub zero_hits: i64,
}

/// Result of one report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    pub day: Day,
    /// Zero reached for the first time today.
    pub first_today: bool,
}

/// Threads that keep the inbox from zero: Screener, Needs answer, and flagged mail elsewhere.
/// App icon badge on paired phones: live threads in the Screener and Needs answer.
pub fn badge_count(c: &Connection) -> DbResult<i64> {
    Ok(c.query_row(
        "SELECT COUNT(*) FROM threads WHERE trashed_at IS NULL
         AND container IN ('screener','needs-answer')",
        [],
        |r| r.get(0),
    )?)
}

pub fn open_count(c: &Connection) -> DbResult<i64> {
    let held = badge_count(c)?;
    let flagged: i64 = c.query_row(
        "SELECT COUNT(*) FROM threads INDEXED BY idx_threads_needs_action
         WHERE trashed_at IS NULL AND needs_action = 1 AND container NOT IN ('done','screener','needs-answer')",
        [],
        |r| r.get(0),
    )?;
    Ok(held + flagged)
}

pub fn enabled(c: &Connection) -> DbResult<bool> {
    Ok(kv_get(c, PREF_KEY)?.as_deref() != Some("0"))
}

pub fn set_enabled(c: &Connection, on: bool) -> DbResult<()> {
    kv_set(c, PREF_KEY, if on { "1" } else { "0" })
}

fn get(c: &Connection, day: &str) -> DbResult<Option<Day>> {
    Ok(c.query_row(
        "SELECT day, visits, peak, zero_at, zero_hits FROM zero_days WHERE day = ?1",
        [day],
        |r| {
            Ok(Day {
                day: r.get(0)?,
                visits: r.get(1)?,
                peak: r.get(2)?,
                zero_at: r.get(3)?,
                zero_hits: r.get(4)?,
            })
        },
    )
    .optional()?)
}

/// Record one visit of `day` with `open` actionable threads.
pub fn record(c: &Connection, day: &str, open: i64, now: i64) -> DbResult<Recorded> {
    let before = get(c, day)?;
    let had_zero = before.as_ref().is_some_and(|d| d.zero_at.is_some());
    let zero = open == 0;
    c.execute(
        "INSERT INTO zero_days(day, visits, peak, zero_at, zero_hits) VALUES (?1, 1, ?2, ?3, ?4)
         ON CONFLICT(day) DO UPDATE SET visits = visits + 1, peak = MAX(peak, ?2),
           zero_at = COALESCE(zero_at, ?3), zero_hits = zero_hits + ?4",
        params![day, open, zero.then_some(now), i64::from(zero)],
    )?;
    Ok(Recorded {
        day: get(c, day)?.expect("just written"),
        first_today: zero && !had_zero,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Streak {
    pub current: i64,
    pub best: i64,
    pub zero_today: bool,
}

/// Streak over all rows. A `today` row without zero is still in progress: it does not end the
/// current streak (a past day without zero does).
pub fn streak(c: &Connection, today: &str) -> DbResult<Streak> {
    let mut stmt =
        c.prepare_cached("SELECT day, zero_at IS NOT NULL FROM zero_days ORDER BY day")?;
    let rows: Vec<(String, bool)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let (mut cur, mut best, mut zero_today) = (0, 0, false);
    for (day, zero) in rows {
        if day == today {
            zero_today = zero;
            if !zero {
                continue;
            }
        }
        cur = if zero { cur + 1 } else { 0 };
        best = best.max(cur);
    }
    Ok(Streak {
        current: cur,
        best,
        zero_today,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Cell {
    Future,
    None,
    Visited,
    Zero,
}

/// `weeks` columns of 7 days (Monday first), the last column holds `today`.
pub fn grid(c: &Connection, today: &str, weeks: i64) -> DbResult<Vec<(String, Cell)>> {
    let Some(t) = day_num(today) else {
        return Ok(Vec::new());
    };
    let monday = t - (t + 3).rem_euclid(7);
    let start = monday - (weeks - 1) * 7;
    let mut stmt = c.prepare_cached("SELECT zero_at IS NOT NULL FROM zero_days WHERE day = ?1")?;
    let mut out = Vec::new();
    for n in start..start + weeks * 7 {
        let day = day_str(n);
        let cell = if n > t {
            Cell::Future
        } else {
            match stmt.query_row([&day], |r| r.get::<_, bool>(0)).optional()? {
                Some(true) => Cell::Zero,
                Some(false) => Cell::Visited,
                None => Cell::None,
            }
        };
        out.push((day, cell));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn db() -> Db {
        Db::open_in_memory().unwrap()
    }

    fn old_open_count(c: &Connection) -> DbResult<i64> {
        Ok(c.query_row(
            "SELECT COUNT(*) FROM threads WHERE trashed_at IS NULL
             AND (container IN ('screener','needs-answer') OR (needs_action = 1 AND container != 'done'))",
            [],
            |r| r.get(0),
        )?)
    }

    #[test]
    fn open_count_matches_old_and_uses_indexes() {
        use crate::db::threads::{Container, NewMessage, upsert_message};
        db().with_conn(|c| {
            let cs = [
                Container::Screener,
                Container::NeedsAnswer,
                Container::Feed,
                Container::Done,
                Container::Waiting,
            ];
            for i in 0..10i64 {
                let m = NewMessage {
                    gm_msgid: i + 1,
                    gm_thrid: 100 + i,
                    imap_uid: i as u32 + 1,
                    message_id_header: format!("<{i}@t>"),
                    from_addr: "a@x.com".into(),
                    subject: "s".into(),
                    received_at: i,
                    ..Default::default()
                };
                upsert_message(c, &m, cs[i as usize % 5])?;
                if i % 2 == 0 {
                    c.execute("UPDATE threads SET needs_action = 1 WHERE gm_thrid = ?1", [100 + i])?;
                }
            }
            crate::db::trash::trash(c, 100)?;
            crate::db::trash::trash(c, 102)?;
            let n = open_count(c)?;
            assert_eq!(n, old_open_count(c)?);
            assert!(n > 0);
            for sql in [
                "SELECT COUNT(*) FROM threads WHERE trashed_at IS NULL
                 AND container IN ('screener','needs-answer')",
                "SELECT COUNT(*) FROM threads INDEXED BY idx_threads_needs_action
                 WHERE trashed_at IS NULL AND needs_action = 1 AND container NOT IN ('done','screener','needs-answer')",
            ] {
                let p: Vec<String> = c
                    .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?
                    .query_map([], |r| r.get::<_, String>(3))?
                    .collect::<Result<_, _>>()?;
                let p = p.join("|");
                // Flagged threads are few: scanning their partial index is the point.
                assert!(p.contains("idx_threads_live") || p.contains("idx_threads_needs_action"), "{p}");
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn day_math_round_trips() {
        assert_eq!(day_num("1970-01-01"), Some(0));
        assert_eq!(day_str(day_num("2026-12-07").unwrap()), "2026-12-07");
        assert_eq!(day_str(day_num("2024-02-29").unwrap() + 1), "2024-03-01");
        assert_eq!(day_num("2026-13-01"), None);
        assert_eq!(day_num("nope"), None);
        assert_eq!(utc_day(86_400 * 5 + 3), 5);
    }

    #[test]
    fn record_tracks_peak_and_first_zero() {
        db().with_conn(|c| {
            let a = record(c, "2026-12-01", 14, 100)?;
            assert!(!a.first_today && a.day.peak == 14 && a.day.zero_at.is_none());
            let b = record(c, "2026-12-01", 3, 200)?;
            assert_eq!((b.day.peak, b.day.visits), (14, 2));
            let z = record(c, "2026-12-01", 0, 300)?;
            assert!(z.first_today && z.day.zero_at == Some(300));
            let z2 = record(c, "2026-12-01", 0, 400)?;
            assert!(!z2.first_today && z2.day.zero_at == Some(300) && z2.day.zero_hits == 2);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn streak_skips_gaps_and_breaks_on_a_miss() {
        db().with_conn(|c| {
            for d in ["2026-11-01", "2026-11-02", "2026-11-05"] {
                record(c, d, 0, 1)?;
            }
            let s = streak(c, "2026-11-06")?;
            assert_eq!((s.current, s.best, s.zero_today), (3, 3, false));
            record(c, "2026-11-06", 4, 2)?; // today, still open: does not end it
            assert_eq!(streak(c, "2026-11-06")?.current, 3);
            record(c, "2026-11-06", 0, 3)?;
            let s = streak(c, "2026-11-06")?;
            assert_eq!((s.current, s.zero_today), (4, true));
            record(c, "2026-11-07", 9, 4)?; // a past day without zero ends it
            let s = streak(c, "2026-11-08")?;
            assert_eq!((s.current, s.best), (0, 4));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn grid_marks_days() {
        db().with_conn(|c| {
            record(c, "2026-12-07", 0, 1)?; // Monday
            record(c, "2026-12-01", 5, 1)?;
            let g = grid(c, "2026-12-08", 2)?;
            assert_eq!(g.len(), 14);
            assert_eq!(g[7], ("2026-12-07".into(), Cell::Zero));
            assert_eq!(g[1], ("2026-12-01".into(), Cell::Visited));
            assert_eq!(g[0].1, Cell::None);
            assert_eq!(g[9].1, Cell::Future);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn pref_defaults_on() {
        db().with_conn(|c| {
            assert!(enabled(c)?);
            set_enabled(c, false)?;
            assert!(!enabled(c)?);
            Ok(())
        })
        .unwrap();
    }
}
