//! Agenda from Google Calendar's "Secret address in iCal format" (read-only HTTPS URL).
//!
//! No OAuth and no persistence: fetched on demand (the caller caches in memory). The feed
//! holds raw VEVENTs, so recurring events are expanded here (DAILY / WEEKLY(+BYDAY) / MONTHLY /
//! YEARLY with INTERVAL, COUNT, UNTIL, EXDATE and RECURRENCE-ID overrides). Times are naive
//! minutes: `Z` times get `offset_min`, `TZID` / floating times are shown as written.

use super::{AgendaEvent, CalendarError, civil_from_days, days_from_civil};
use crate::config::CalendarConfig;
use crate::ics::{parse_line, unescape, unfold};
use std::collections::HashSet;
use std::time::Duration;

const MAX_BYTES: usize = 10 * 1024 * 1024;
const MAX_EVENTS: usize = 500;

/// Fetch the feed and build the agenda for the configured window. Errors never contain the URL.
pub async fn fetch(cfg: &CalendarConfig, url: &str) -> Result<Vec<AgendaEvent>, CalendarError> {
    let loopback = url.starts_with("http://127.0.0.1") || url.starts_with("http://localhost");
    if !url.starts_with("https://") && !loopback {
        return Err(CalendarError::Http("iCal URL must be https".into()));
    }
    let err = |e: reqwest::Error| CalendarError::Http(e.without_url().to_string());
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(err)?;
    let resp = client.get(url).send().await.map_err(err)?;
    if !resp.status().is_success() {
        return Err(CalendarError::Http(format!("ical feed: {}", resp.status())));
    }
    let body = resp.bytes().await.map_err(err)?;
    if body.len() > MAX_BYTES {
        return Err(CalendarError::Http("ical feed too large".into()));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let today = (now + i64::from(cfg.ical_offset_minutes) * 60).div_euclid(86_400);
    let ev = events(
        &String::from_utf8_lossy(&body),
        today,
        i64::from(cfg.days.clamp(1, 31)),
        cfg.ical_offset_minutes,
    );
    tracing::info!(bytes = body.len(), events = ev.len(), "ical feed loaded");
    Ok(ev)
}

/// `Time`: naive minutes since 1970-01-01 plus whether it is a date only.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct T {
    min: i64,
    date_only: bool,
}

#[derive(Default)]
struct Raw {
    uid: String,
    summary: String,
    location: String,
    start: Option<T>,
    end: Option<T>,
    rrule: Option<String>,
    exdates: Vec<i64>,
    recurrence_id: Option<i64>,
    cancelled: bool,
}

fn parse_time(value: &str, utc: bool, off: i32) -> Option<T> {
    let v = value.trim();
    let n = |a: usize, b: usize| v.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(4, 6)?, n(6, 8)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let days = days_from_civil(y, m, d);
    if v.len() < 15 || v.as_bytes()[8] != b'T' {
        return Some(T {
            min: days * 1440,
            date_only: true,
        });
    }
    let mut min = days * 1440 + n(9, 11)? * 60 + n(11, 13)?;
    if utc || v.ends_with('Z') {
        min += i64::from(off);
    }
    Some(T {
        min,
        date_only: false,
    })
}

/// VEVENTs that can touch `[from_day, to_day)`: recurring ones, overrides, and single
/// events starting within a day of the window. Google's feed holds the whole history, so
/// filtering (not a count cap) keeps memory small without dropping upcoming events.
fn parse_raws(text: &str, off: i32, from_day: i64, to_day: i64) -> Vec<Raw> {
    let relevant = |r: &Raw| {
        r.rrule.is_some()
            || r.recurrence_id.is_some()
            || r.start.is_some_and(|t| {
                let d = t.min.div_euclid(1440);
                d >= from_day - 1 && d <= to_day
            })
    };
    let mut out = Vec::new();
    let mut cur: Option<Raw> = None;
    let mut sub = 0usize;
    for line in unfold(text) {
        let Some(p) = parse_line(&line) else { continue };
        let up = p.value.trim().to_ascii_uppercase();
        let Some(ev) = cur.as_mut() else {
            if p.name == "BEGIN" && up == "VEVENT" {
                cur = Some(Raw::default());
            }
            continue;
        };
        match p.name.as_str() {
            "BEGIN" => sub += 1,
            "END" if sub > 0 => sub -= 1,
            "END" if up == "VEVENT" => out.extend(cur.take().filter(|r| relevant(r))),
            _ if sub > 0 => {}
            "UID" => ev.uid = p.value.trim().to_string(),
            "SUMMARY" => ev.summary = unescape(p.value),
            "LOCATION" => ev.location = unescape(p.value),
            "STATUS" => ev.cancelled = up == "CANCELLED",
            "RRULE" => ev.rrule = Some(up),
            "DTSTART" => ev.start = parse_time(p.value, false, off),
            "DTEND" => ev.end = parse_time(p.value, false, off),
            "RECURRENCE-ID" => ev.recurrence_id = parse_time(p.value, false, off).map(|t| t.min),
            "EXDATE" => ev.exdates.extend(
                p.value
                    .split(',')
                    .filter_map(|v| parse_time(v, false, off))
                    .map(|t| t.min),
            ),
            _ => {}
        }
        if out.len() >= MAX_EVENTS * 20 {
            break;
        }
    }
    out
}

struct Rule {
    freq: String,
    interval: i64,
    count: Option<usize>,
    until: Option<i64>,
    byday: Vec<i64>,
}

/// 0 = Monday.
fn weekday(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

fn parse_rule(r: &str, off: i32) -> Rule {
    let mut rule = Rule {
        freq: String::new(),
        interval: 1,
        count: None,
        until: None,
        byday: Vec::new(),
    };
    for part in r.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        match k {
            "FREQ" => rule.freq = v.to_string(),
            "INTERVAL" => rule.interval = v.parse().unwrap_or(1).max(1),
            "COUNT" => rule.count = v.parse().ok(),
            "UNTIL" => {
                rule.until = parse_time(v, false, off)
                    .map(|t| if t.date_only { t.min + 1439 } else { t.min })
            }
            "BYDAY" => {
                rule.byday = v
                    .split(',')
                    .filter_map(|d| {
                        let d = d.trim_start_matches(|c: char| {
                            c.is_ascii_digit() || c == '-' || c == '+'
                        });
                        ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
                            .iter()
                            .position(|x| *x == d)
                            .map(|i| i as i64)
                    })
                    .collect()
            }
            _ => {}
        }
    }
    rule
}

/// Start minutes of every occurrence whose day lies in `[from_day, to_day)`.
fn occurrences(start: T, rule: &Rule, from_day: i64, to_day: i64) -> Vec<i64> {
    let day0 = start.min.div_euclid(1440);
    let tod = start.min.rem_euclid(1440);
    let mut out = Vec::new();
    let mut seen = 0usize;
    let mut push = |day: i64, out: &mut Vec<i64>| -> bool {
        let m = day * 1440 + tod;
        if rule.until.is_some_and(|u| m > u) || rule.count.is_some_and(|c| seen >= c) {
            return false;
        }
        seen += 1;
        if day >= from_day && day < to_day {
            out.push(m);
        }
        true
    };
    // Without COUNT, earlier occurrences need not be counted: start just before the window
    // so a rule that began decades ago still reaches today within the loop bound.
    let skip = |period: i64, first: i64| {
        if rule.count.is_some() {
            0
        } else {
            ((from_day - first).div_euclid(period) - 1).max(0)
        }
    };
    let k0 = match rule.freq.as_str() {
        "DAILY" => skip(rule.interval, day0),
        "WEEKLY" => skip(7 * rule.interval, day0 - weekday(day0)),
        _ => 0,
    };
    for k in k0..k0 + 5000 {
        match rule.freq.as_str() {
            "DAILY" => {
                let day = day0 + k * rule.interval;
                if day >= to_day || !push(day, &mut out) {
                    break;
                }
            }
            "WEEKLY" => {
                let wk = day0 - weekday(day0) + k * 7 * rule.interval;
                if wk >= to_day {
                    break;
                }
                let mut days: Vec<i64> = if rule.byday.is_empty() {
                    vec![weekday(day0)]
                } else {
                    rule.byday.clone()
                };
                days.sort_unstable();
                let mut stop = false;
                for wd in days {
                    if wk + wd >= day0 && !push(wk + wd, &mut out) {
                        stop = true;
                        break;
                    }
                }
                if stop {
                    break;
                }
            }
            "MONTHLY" | "YEARLY" => {
                let (y, m, d) = civil_from_days(day0);
                let (y2, m2) = if rule.freq == "YEARLY" {
                    (y + k * rule.interval, m)
                } else {
                    let t = m - 1 + k * rule.interval;
                    (y + t.div_euclid(12), t.rem_euclid(12) + 1)
                };
                let day = days_from_civil(y2, m2, d);
                if day >= to_day + 31 {
                    break;
                }
                if civil_from_days(day) == (y2, m2, d) && !push(day, &mut out) {
                    break;
                }
            }
            _ => break,
        }
    }
    out
}

fn hhmm(min: i64) -> String {
    let t = min.rem_euclid(1440);
    format!("{:02}:{:02}", t / 60, t % 60)
}

fn day_str(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Agenda for the days `[today, today + days)` (`today` = days since epoch), sorted.
pub fn events(text: &str, today: i64, days: i64, off: i32) -> Vec<AgendaEvent> {
    let (from, to) = (today, today + days);
    let raws = parse_raws(text, off, from, to);
    // Overridden occurrences (uid, original start) are replaced by their own VEVENT.
    let overridden: HashSet<(String, i64)> = raws
        .iter()
        .filter_map(|r| r.recurrence_id.map(|m| (r.uid.clone(), m)))
        .collect();
    let mut out = Vec::new();
    for r in &raws {
        if r.cancelled {
            continue;
        }
        let Some(start) = r.start else { continue };
        let dur = r.end.map(|e| e.min - start.min).filter(|d| *d >= 0);
        let starts = match (&r.rrule, r.recurrence_id) {
            (Some(rr), None) => occurrences(start, &parse_rule(rr, off), from, to)
                .into_iter()
                .filter(|m| !r.exdates.contains(m) && !overridden.contains(&(r.uid.clone(), *m)))
                .collect(),
            _ => vec![start.min],
        };
        for m in starts {
            let day = m.div_euclid(1440);
            if day < from || day >= to {
                continue;
            }
            let summary = r.summary.trim();
            out.push(AgendaEvent {
                id: String::new(),
                summary: if summary.is_empty() {
                    "(no title)".into()
                } else {
                    summary.into()
                },
                day: day_str(day),
                start: (!start.date_only).then(|| hhmm(m)),
                end: dur.filter(|_| !start.date_only).map(|d| hhmm(m + d)),
                location: r.location.clone(),
                html_link: String::new(),
            });
        }
        if out.len() >= MAX_EVENTS {
            break;
        }
    }
    out.sort_by(|a, b| (&a.day, &a.start, &a.summary).cmp(&(&b.day, &b.start, &b.summary)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap(body: &str) -> String {
        format!("BEGIN:VCALENDAR\r\n{body}END:VCALENDAR\r\n")
    }
    const TODAY: i64 = 20_794; // 2026-12-07 (Monday)

    #[test]
    fn today_const_is_monday_2026_12_07() {
        assert_eq!(day_str(TODAY), "2026-12-07");
        assert_eq!(weekday(TODAY), 0);
    }

    #[test]
    fn single_events_utc_offset_allday_cancelled() {
        let t = wrap(
            "BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Lunch\\, team\r\nLOCATION:Cafe\r\nDTSTART:20261208T110000Z\r\nDTEND:20261208T120000Z\r\nBEGIN:VALARM\r\nSUMMARY:no\r\nEND:VALARM\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Holiday\r\nDTSTART;VALUE=DATE:20261209\r\nDTEND;VALUE=DATE:20261210\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:c\r\nSUMMARY:X\r\nSTATUS:CANCELLED\r\nDTSTART:20261208T090000Z\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:Far\r\nDTSTART:20270301T090000Z\r\nEND:VEVENT\r\n",
        );
        let ev = events(&t, TODAY, 7, 60);
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].summary, "Lunch, team");
        assert_eq!(
            (
                ev[0].day.as_str(),
                ev[0].start.as_deref(),
                ev[0].end.as_deref()
            ),
            ("2026-12-08", Some("12:00"), Some("13:00"))
        );
        assert_eq!(ev[0].location, "Cafe");
        assert_eq!(
            (ev[1].summary.as_str(), ev[1].start.clone()),
            ("Holiday", None)
        );
    }

    #[test]
    fn weekly_byday_exdate_and_override() {
        let t = wrap(
            "BEGIN:VEVENT\r\nUID:w\r\nSUMMARY:Standup\r\nDTSTART;TZID=Europe/Prague:20261130T093000\r\nDTEND;TZID=Europe/Prague:20261130T094500\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE\r\nEXDATE;TZID=Europe/Prague:20261209T093000\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:w\r\nSUMMARY:Standup moved\r\nRECURRENCE-ID;TZID=Europe/Prague:20261207T093000\r\nDTSTART;TZID=Europe/Prague:20261207T140000\r\nDTEND;TZID=Europe/Prague:20261207T141500\r\nEND:VEVENT\r\n",
        );
        let ev = events(&t, TODAY, 7, 0);
        // Mon 7 moved to 14:00, Wed 9 excluded, Mon 14 is outside the 7-day window.
        assert_eq!(ev.len(), 1, "{ev:?}");
        assert_eq!(
            (ev[0].summary.as_str(), ev[0].start.as_deref()),
            ("Standup moved", Some("14:00"))
        );
        let ev = events(&t, TODAY, 8, 0);
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[1].day, "2026-12-14");
    }

    #[test]
    fn daily_count_monthly_yearly_until() {
        let t = wrap(
            "BEGIN:VEVENT\r\nUID:1\r\nSUMMARY:Pill\r\nDTSTART:20261205T080000\r\nRRULE:FREQ=DAILY;COUNT=4\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:2\r\nSUMMARY:Rent\r\nDTSTART;VALUE=DATE:20260110\r\nRRULE:FREQ=MONTHLY\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:3\r\nSUMMARY:Birthday\r\nDTSTART;VALUE=DATE:19900101\r\nRRULE:FREQ=YEARLY\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:4\r\nSUMMARY:Over\r\nDTSTART:20261201T080000\r\nRRULE:FREQ=DAILY;UNTIL=20261207T235959Z\r\nEND:VEVENT\r\n",
        );
        let ev = events(&t, TODAY, 10, 0);
        let names: Vec<_> = ev
            .iter()
            .map(|e| (e.summary.as_str(), e.day.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("Over", "2026-12-07"),
                ("Pill", "2026-12-07"),
                ("Pill", "2026-12-08"),
                ("Rent", "2026-12-10")
            ]
        );
    }

    #[test]
    fn long_history_still_finds_upcoming() {
        // Google's feed lists every event ever, oldest first: thousands of past events
        // must not hide the upcoming ones.
        let mut body = String::new();
        for i in 0..3000 {
            body.push_str(&format!(
                "BEGIN:VEVENT\r\nUID:old{i}\r\nSUMMARY:Old\r\nDTSTART:20150101T090000Z\r\nEND:VEVENT\r\n"
            ));
        }
        body.push_str(
            "BEGIN:VEVENT\r\nUID:n\r\nSUMMARY:Next\r\nDTSTART:20261208T090000Z\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:Standup\r\nDTSTART:19950102T090000\r\nRRULE:FREQ=DAILY\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:w\r\nSUMMARY:Gym\r\nDTSTART:19800101T180000\r\nRRULE:FREQ=WEEKLY;BYDAY=TU\r\nEND:VEVENT\r\n",
        );
        let ev = events(&wrap(&body), TODAY, 3, 0);
        let names: Vec<_> = ev
            .iter()
            .map(|e| (e.summary.as_str(), e.day.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("Standup", "2026-12-07"),
                ("Next", "2026-12-08"),
                ("Standup", "2026-12-08"),
                ("Gym", "2026-12-08"),
                ("Standup", "2026-12-09"),
            ]
        );
    }

    #[test]
    fn garbage_is_empty() {
        assert!(events("not a calendar", TODAY, 7, 0).is_empty());
    }

    #[tokio::test]
    async fn fetch_end_to_end_and_error_hides_url() {
        use axum::{Router, routing::get};
        let app = Router::new().route(
            "/secret-token/basic.ics",
            get(|| async {
                wrap("BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Now\r\nDTSTART;VALUE=DATE:20991231\r\nRRULE:FREQ=DAILY\r\nEND:VEVENT\r\n")
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let cfg = CalendarConfig::default();
        let url = format!("http://{addr}/secret-token/basic.ics");
        assert!(fetch(&cfg, &url).await.unwrap().is_empty()); // starts in 2099: nothing in window
        let bad = format!("http://{addr}/secret-token/missing.ics");
        let e = fetch(&cfg, &bad).await.unwrap_err().to_string();
        assert!(e.contains("404") && !e.contains("secret-token"), "{e}");
        let e = fetch(&cfg, "http://example.com/secret-token")
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("https") && !e.contains("secret-token"));
    }
}
