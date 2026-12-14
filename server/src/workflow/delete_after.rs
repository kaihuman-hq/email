//! Scheduled deletion: the Gmail labels `To be deleted` and `Delete/YYYY-MM-DD` are the truth.

use crate::calendar::{civil_from_days, days_from_civil};

pub const TO_BE_DELETED: &str = "To be deleted";
pub const PREFIX: &str = "Delete/";

/// `Delete/YYYY-MM-DD` for the UTC date `days` after `now_unix`.
pub fn label_for(now_unix: i64, days: u32) -> String {
    let (y, m, d) = civil_from_days(now_unix.div_euclid(86_400) + i64::from(days));
    format!("{PREFIX}{y:04}-{m:02}-{d:02}")
}

/// Epoch day of a `Delete/YYYY-MM-DD` label; `None` when malformed.
pub fn parse(label: &str) -> Option<i64> {
    let b = label.strip_prefix(PREFIX)?.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let s = &b[r];
        s.iter()
            .all(u8::is_ascii_digit)
            .then(|| s.iter().fold(0i64, |a, c| a * 10 + i64::from(*c - b'0')))
    };
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let day = days_from_civil(y, m, d);
    (civil_from_days(day) == (y, m, d)).then_some(day)
}

/// Labels that belong to the schedule (hidden as plain label chips).
pub fn is_schedule_label(name: &str) -> bool {
    name.eq_ignore_ascii_case(TO_BE_DELETED) || parse(name).is_some()
}

/// `YYYY-MM-DD` of a valid schedule label.
pub fn date_of(label: &str) -> Option<String> {
    parse(label)?;
    label.strip_prefix(PREFIX).map(str::to_string)
}

/// Chip text such as "Deletes 14 Mar".
pub fn chip_text(label: &str) -> Option<String> {
    const MON: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (_, m, d) = civil_from_days(parse(label)?);
    Some(format!("Deletes {d} {}", MON[(m - 1) as usize]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_round_trip() {
        // 2026-12-14 00:00 UTC
        let now = days_from_civil(2026, 12, 14) * 86_400 + 5;
        assert_eq!(label_for(now, 30), "Delete/2027-01-13");
        assert_eq!(
            parse("Delete/2027-01-13"),
            Some(days_from_civil(2027, 1, 13))
        );
        assert_eq!(
            chip_text("Delete/2027-03-14").as_deref(),
            Some("Deletes 14 Mar")
        );
        assert_eq!(date_of("Delete/2027-03-14").as_deref(), Some("2027-03-14"));
    }

    #[test]
    fn malformed_is_none() {
        for l in [
            "Delete/2027-13-01",
            "Delete/2027-02-30",
            "Delete/2027-1-01",
            "Delete/x",
            "Delete/",
            "Delete/2027-01-011",
            "Delete/+027-01-01",
            "Other/2027-01-01",
        ] {
            assert_eq!(parse(l), None, "{l}");
            assert_eq!(chip_text(l), None);
        }
    }

    #[test]
    fn schedule_labels() {
        assert!(is_schedule_label("to be deleted"));
        assert!(is_schedule_label("Delete/2027-01-01"));
        assert!(!is_schedule_label("Delete/junk"));
        assert!(!is_schedule_label("Deleted items"));
    }
}
