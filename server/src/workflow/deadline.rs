//! Deadlines in machine mail (zero round 2): "Action needed by Jan 8, 2027", "will end on
//! Dec 31, 2026", "fällig bis 08.01.2027". A pure reader over the subject and the start of
//! the body; the caller sets a reminder the day before, so the mail can leave the open lists
//! until it matters.

use crate::calendar::{civil_from_days, days_from_civil};

/// Words that make a following date a deadline (lower case, whole words).
const TRIGGERS: &[&str] = &[
    "by",
    "until",
    "till",
    "before",
    "due",
    "ends",
    "end",
    "expires",
    "expire",
    "expiring",
    "deadline",
    "renews",
    "renew",
    "cancelled",
    "canceled",
    "bis",
    "fällig",
    "endet",
    "ab",
    "zum",
    "spätestens",
    "läuft",
    "gültig",
];

const MONTHS: &[(&str, i64)] = &[
    ("january", 1),
    ("jan", 1),
    ("januar", 1),
    ("jänner", 1),
    ("february", 2),
    ("feb", 2),
    ("februar", 2),
    ("march", 3),
    ("mar", 3),
    ("märz", 3),
    ("maerz", 3),
    ("april", 4),
    ("apr", 4),
    ("may", 5),
    ("mai", 5),
    ("june", 6),
    ("jun", 6),
    ("juni", 6),
    ("july", 7),
    ("jul", 7),
    ("juli", 7),
    ("august", 8),
    ("aug", 8),
    ("september", 9),
    ("sep", 9),
    ("sept", 9),
    ("october", 10),
    ("oct", 10),
    ("oktober", 10),
    ("okt", 10),
    ("november", 11),
    ("nov", 11),
    ("december", 12),
    ("dec", 12),
    ("dezember", 12),
    ("dez", 12),
];

/// How many words after a trigger a date may start ("ends on Dec 31": two).
const REACH: usize = 3;

/// Characters of the body read after the subject.
const BODY_CHARS: usize = 600;

/// The first deadline in `subject`, else in the start of `body`: unix seconds of that day,
/// 00:00 UTC. Only dates after `now` and within a year count; a date without a year takes
/// the next one that is not in the past.
pub fn find(subject: &str, body: &str, now: i64) -> Option<i64> {
    let head: String = body.chars().take(BODY_CHARS).collect();
    scan(subject, now).or_else(|| scan(&head, now))
}

fn scan(text: &str, now: i64) -> Option<i64> {
    let words = tokens(text);
    let today = now.div_euclid(86_400);
    for (i, w) in words.iter().enumerate() {
        if !TRIGGERS.contains(&w.as_str()) {
            continue;
        }
        for start in i + 1..(i + 1 + REACH).min(words.len()) {
            if let Some(day) = date_at(&words[start..], today) {
                if day > today && day <= today + 366 {
                    return Some(day * 86_400);
                }
                break;
            }
        }
    }
    None
}

/// Lower-case words; `.`, `/`, `-` stay inside a word so `08.01.2027` is one token.
fn tokens(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | '/' | '-')))
        .map(|w| w.trim_matches(|c| matches!(c, '.' | '-' | '/')).to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

/// A date starting at `w[0]`, as days since 1970.
fn date_at(w: &[String], today: i64) -> Option<i64> {
    let first = w.first()?;
    if let Some(d) = numeric(first, today) {
        return Some(d);
    }
    // "jan 8 2027", "january 8th"
    if let Some(m) = month(first) {
        let d = day(w.get(1)?)?;
        let y = w.get(2).and_then(|y| year(y));
        return civil(y, m, d, today);
    }
    // "8 jan 2027", "8th of january", "31 dezember"
    let d = day(first)?;
    let mut k = 1;
    if w.get(k).is_some_and(|x| x == "of") {
        k += 1;
    }
    let m = month(w.get(k)?)?;
    let y = w.get(k + 1).and_then(|y| year(y));
    civil(y, m, d, today)
}

/// `2027-01-08`, `08.01.2027`, `08.01.` (trimmed to `08.01`), `8/1/2027` is ambiguous: skipped.
fn numeric(t: &str, today: i64) -> Option<i64> {
    let parts: Vec<&str> = t.split(['-', '.']).collect();
    let n = |s: &str| s.parse::<i64>().ok();
    if t.contains('-') && parts.len() == 3 && parts[0].len() == 4 {
        return civil(Some(n(parts[0])?), n(parts[1])?, n(parts[2])?, today);
    }
    if t.contains('.') && (parts.len() == 2 || parts.len() == 3) {
        let y = match parts.get(2) {
            Some(y) => Some(year(y)?),
            None => None,
        };
        return civil(y, n(parts[1])?, n(parts[0])?, today);
    }
    None
}

fn month(t: &str) -> Option<i64> {
    MONTHS.iter().find(|(name, _)| *name == t).map(|(_, m)| *m)
}

fn day(t: &str) -> Option<i64> {
    let digits = t.trim_end_matches(|c: char| c.is_alphabetic());
    let suffix = &t[digits.len()..];
    if !matches!(suffix, "" | "st" | "nd" | "rd" | "th") || digits.is_empty() || digits.len() > 2 {
        return None;
    }
    digits.parse().ok().filter(|d| (1..=31).contains(d))
}

fn year(t: &str) -> Option<i64> {
    let y: i64 = t.parse().ok()?;
    match t.len() {
        4 if (2000..=2100).contains(&y) => Some(y),
        2 => Some(2000 + y),
        _ => None,
    }
}

/// Days since 1970 for `y-m-d`; with no year, this year's date or, when past, next year's.
fn civil(y: Option<i64>, m: i64, d: i64, today: i64) -> Option<i64> {
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let valid = |y: i64| {
        let n = days_from_civil(y, m, d);
        (civil_from_days(n) == (y, m, d)).then_some(n)
    };
    match y {
        Some(y) => valid(y),
        None => {
            let (cy, _, _) = civil_from_days(today);
            match valid(cy) {
                Some(n) if n > today => Some(n),
                _ => valid(cy + 1),
            }
        }
    }
}

/// When to remind about a deadline at `day` (00:00 UTC): 07:00 UTC the day before. `None`
/// when that is less than a day away, so mail due tomorrow stays where it is.
pub fn remind_at(day: i64, now: i64) -> Option<i64> {
    let at = day - 86_400 + 7 * 3600;
    (at - now >= 86_400).then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-25 12:00 UTC.
    const NOW: i64 = 1_798_200_000;

    fn ymd(t: i64) -> (i64, i64, i64) {
        civil_from_days(t / 86_400)
    }

    fn f(s: &str) -> Option<(i64, i64, i64)> {
        find(s, "", NOW).map(ymd)
    }

    #[test]
    fn now_is_christmas() {
        assert_eq!(ymd(NOW), (2026, 12, 25));
    }

    #[test]
    fn english_subjects() {
        assert_eq!(
            f("Action needed (by Jan 8, 2027): edge certificate key size upgrading to P-384"),
            Some((2027, 1, 8))
        );
        assert_eq!(
            f("Your introductory price for Google One will end on Dec 31, 2026"),
            Some((2026, 12, 31))
        );
        assert_eq!(f("Offer expires 3rd of February"), Some((2027, 2, 3)));
        assert_eq!(f("Payment due 2027-01-15"), Some((2027, 1, 15)));
        assert_eq!(f("Renews on January 2nd"), Some((2027, 1, 2)));
    }

    #[test]
    fn german_subjects() {
        assert_eq!(f("Rechnung fällig bis 08.01.2027"), Some((2027, 1, 8)));
        assert_eq!(f("Ihr Abo endet am 31. Dezember"), Some((2026, 12, 31)));
        assert_eq!(f("Bitte bis zum 15.01. bestätigen"), Some((2027, 1, 15)));
    }

    #[test]
    fn body_start_counts_when_the_subject_has_none() {
        let d = find(
            "You've canceled your Google AI Pro plan",
            "Your subscription will end on Dec 31, 2026",
            NOW,
        );
        assert_eq!(d.map(ymd), Some((2026, 12, 31)));
        let far = format!("{} ends Jan 9, 2027", "x ".repeat(400));
        assert_eq!(find("Hello", &far, NOW), None);
    }

    #[test]
    fn no_trigger_past_or_far_dates_are_ignored() {
        assert_eq!(f("Your statement for Jan 8, 2027"), None);
        assert_eq!(f("Offer ended by Dec 1, 2026"), None);
        assert_eq!(f("Valid until Jan 8, 2029"), None);
        assert_eq!(f("Build 2027-13-40 ends"), None);
        assert_eq!(f("by 8/1/2027"), None);
        assert_eq!(f("Release 1.2.3 by tomorrow"), None);
        assert_eq!(f("Feb 30 deadline by Feb 30"), None);
    }

    #[test]
    fn reminder_is_the_morning_before_and_never_too_soon() {
        let day = days_from_civil(2027, 1, 8) * 86_400;
        let at = remind_at(day, NOW).unwrap();
        assert_eq!(ymd(at), (2027, 1, 7));
        assert_eq!(at % 86_400, 7 * 3600);
        let tomorrow = days_from_civil(2026, 12, 26) * 86_400;
        assert_eq!(remind_at(tomorrow, NOW), None);
    }
}
