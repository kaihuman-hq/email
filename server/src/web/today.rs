//! Today (`GET /today?tzo=<minutes>`, v21 WP-B, design `docs/plans/v21-r3.md` D2): the local day in
//! one request. Sections (empty ones are not rendered): Agenda, Needs you, To do, Due today,
//! Replies you owe, No answer yet, Problems. Thread sections are `section.quad` with ordinary unstacked rows, so the
//! list keys, `[` `]` and the row actions work as in the Overview. A thread shows once, in the
//! first section it qualifies for (row ids are unique per page).

use std::collections::HashSet;

use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use maud::{Markup, html};
use serde::Deserialize;

use super::error::AppResult;
use super::routes::{fill_sender_counts, my_addrs, row_meta};
use super::templates::{self, RowMeta, icon};
use super::{AppState, empty};
use crate::calendar::{rfc3339_utc, store};
use crate::db::now_unix;
use crate::db::threads::{self, ThreadRow};
use crate::db::today::{self, DueKind};
use crate::db::{DbResult, imap_queue, outbox, thread_state, workflow as wf};

/// Rows per section; "All N" opens the full list.
const CAP: usize = 20;
/// Waiting threads count as "no answer yet" after this many days.
const STALE_DAYS: i64 = 3;
/// A Waiting thread with no message at all for this long is listed too (zero round 3).
const QUIET_DAYS: i64 = 14;
/// Needs answer mail from someone else older than this is a reply I owe (zero round 3).
const OWED_DAYS: i64 = 3;

pub fn router() -> Router<AppState> {
    Router::new().route("/today", get(today_view))
}

#[derive(Deserialize)]
struct TodayQuery {
    tzo: Option<String>,
}

/// One calendar line of the Agenda section.
pub struct Ev {
    pub when: String,
    pub summary: String,
    pub day: String,
}

pub struct Sec {
    pub key: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub total: usize,
    /// "All N" target (none: the section is the whole list).
    pub open: Option<&'static str>,
    pub rows: Vec<(ThreadRow, RowMeta)>,
    /// Row note by thread ("wakes 14:00"), for Due today.
    pub notes: Vec<(i64, String)>,
}

#[derive(Default)]
pub struct Day {
    pub date: String,
    pub agenda: Vec<Ev>,
    pub secs: Vec<Sec>,
    pub send_failed: i64,
    pub sync_problems: i64,
}

fn clamp_tzo(raw: Option<&str>) -> i64 {
    raw.and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(0)
        .clamp(-840, 840)
}

/// `[start, end)` of the browser's local day as unix seconds.
pub fn day_bounds(now: i64, tzo: i64) -> (i64, i64) {
    let start = (now - tzo * 60).div_euclid(86_400) * 86_400 + tzo * 60;
    (start, start + 86_400)
}

fn local(ts: i64, tzo: i64) -> String {
    rfc3339_utc(ts - tzo * 60)
}

/// `Tuesday 8 December` from `YYYY-MM-DD`.
pub fn date_label(day: &str) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const DAYS: [&str; 7] = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ];
    let p: Vec<i64> = day.split('-').filter_map(|x| x.parse().ok()).collect();
    let [y, m, d] = p[..] else {
        return day.to_string();
    };
    if !(1..=12).contains(&m) {
        return day.to_string();
    }
    // Days since 1970-01-01 (proleptic Gregorian, Howard Hinnant's algorithm).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    format!(
        "{} {} {}",
        DAYS[days.rem_euclid(7) as usize],
        d,
        MONTHS[(m - 1) as usize]
    )
}

fn rows_of(
    c: &rusqlite::Connection,
    me: &[String],
    list: Vec<ThreadRow>,
    seen: &mut HashSet<i64>,
) -> DbResult<(Vec<(ThreadRow, RowMeta)>, usize)> {
    let mut rows = Vec::new();
    let mut dropped = 0;
    for t in list {
        if seen.insert(t.gm_thrid) {
            let m = row_meta(c, me, t.gm_thrid)?;
            rows.push((t, m));
        } else {
            dropped += 1;
        }
    }
    fill_sender_counts(c, me, &mut rows)?;
    Ok((rows, dropped))
}

/// Everything except the calendar (that one is async).
pub fn load(c: &rusqlite::Connection, me: &[String], now: i64, tzo: i64) -> DbResult<Day> {
    let (from, to) = day_bounds(now, tzo);
    let mut seen = HashSet::new();
    let mut secs = Vec::new();
    // 2. Needs you.
    let needs_total = threads::needs_action_count(c)? as usize;
    let list: Vec<ThreadRow> = wf::needs_action_threads(c, CAP as i64 + 20)?
        .into_iter()
        .map(|i| i.thread)
        .collect();
    let (mut rows, _) = rows_of(c, me, list, &mut seen)?;
    rows.truncate(CAP);
    secs.push(Sec {
        key: "needs",
        title: "Needs you",
        icon: "flag",
        total: needs_total,
        open: Some("/view/needs-action"),
        rows,
        notes: vec![],
    });
    // 3. To do.
    let todo_total = thread_state::todo_counts(c)?.0 as usize;
    let mut list = thread_state::todo_threads(c, CAP as i64 + 20)?;
    for t in &mut list {
        t.container = "todo".into();
    }
    let (mut rows, dropped) = rows_of(c, me, list, &mut seen)?;
    rows.truncate(CAP);
    let todo_total = todo_total - dropped;
    secs.push(Sec {
        key: "todo",
        title: "To do",
        icon: "todo",
        total: todo_total,
        open: Some("/view/todos"),
        rows,
        notes: vec![],
    });
    // 4. Due today.
    let due = today::due_between(c, from, to)?;
    let total = due.len();
    let mut notes = Vec::new();
    let mut list = Vec::new();
    for d in due {
        let hhmm = local(d.at, tzo)[11..16].to_string();
        let n = match d.kind {
            DueKind::Snooze => format!("wakes {hhmm}"),
            DueKind::Reminder => format!("reminder {hhmm}"),
        };
        notes.push((d.thread.gm_thrid, n));
        list.push(d.thread);
    }
    let (mut rows, dropped) = rows_of(c, me, list, &mut seen)?;
    rows.truncate(CAP);
    let total = total - dropped;
    secs.push(Sec {
        key: "due",
        title: "Due today",
        icon: "clock",
        total,
        open: None,
        rows,
        notes,
    });
    // 5. Replies you owe: Needs answer mail someone sent days ago.
    let owed = today::owed_replies(c, me, now, OWED_DAYS)?;
    let total = owed.len();
    let notes = age_notes(&owed, now);
    let (mut rows, dropped) = rows_of(c, me, owed, &mut seen)?;
    rows.truncate(CAP);
    let total = total - dropped;
    secs.push(Sec {
        key: "owed",
        title: "Replies you owe",
        icon: "reply",
        total,
        open: Some("/containers/needs-answer"),
        rows,
        notes,
    });
    // 6. No answer yet.
    let stale = today::stale_waiting(c, me, now, STALE_DAYS, QUIET_DAYS)?;
    let total = stale.len();
    let notes = age_notes(&stale, now);
    let (mut rows, dropped) = rows_of(c, me, stale, &mut seen)?;
    rows.truncate(CAP);
    let total = total - dropped;
    secs.push(Sec {
        key: "stale",
        title: "No answer yet",
        icon: "waiting",
        total,
        open: Some("/containers/waiting"),
        rows,
        notes,
    });
    // The counts above are per section; a thread shown earlier is not repeated, so a section
    // whose rows were all shown before has nothing left to list and is left out.
    secs.retain(|s| !s.rows.is_empty());
    Ok(Day {
        date: local(from + 3600, tzo)[..10].to_string(),
        agenda: vec![],
        secs,
        send_failed: outbox::count_failed(c).unwrap_or(0),
        sync_problems: imap_queue::count_parked(c)?,
    })
}

async fn agenda(s: &AppState, now: i64, tzo: i64) -> Vec<Ev> {
    let (from, to) = day_bounds(now, tzo);
    let Ok(l) = store::events(s, from, to, false).await else {
        return vec![];
    };
    let today = local(from + 3600, tzo)[..10].to_string();
    let mut ev: Vec<(i64, Ev)> = l
        .events
        .iter()
        .filter(|e| e.status != "cancelled" && e.my_status != "declined")
        .filter(|e| {
            if e.all_day {
                e.start_date.as_deref().is_some_and(|d| d <= today.as_str())
                    && e.end_date.as_deref().is_none_or(|d| d > today.as_str())
            } else {
                e.start_ts < to && e.end_ts.max(e.start_ts + 1) > from
            }
        })
        .map(|e| {
            let when = if e.all_day {
                "All day".to_string()
            } else {
                local(e.start_ts.max(from), tzo)[11..16].to_string()
            };
            let summary = if e.summary.trim().is_empty() {
                "(no title)".into()
            } else {
                e.summary.clone()
            };
            (
                if e.all_day { i64::MIN } else { e.start_ts },
                Ev {
                    when,
                    summary,
                    day: today.clone(),
                },
            )
        })
        .collect();
    ev.sort_by_key(|(k, _)| *k);
    ev.into_iter().map(|(_, e)| e).collect()
}

/// "9 days" for each thread: how long it has been quiet.
fn age_notes(list: &[ThreadRow], now: i64) -> Vec<(i64, String)> {
    list.iter()
        .map(|t| {
            let d = ((now - t.last_message_at) / 86_400).max(1);
            (
                t.gm_thrid,
                format!("{d} day{}", if d == 1 { "" } else { "s" }),
            )
        })
        .collect()
}

fn note_row(markup: String, note: &str) -> String {
    // Each row is one `<li ...>`; the note rides on it as `data-due` and as the first chip of
    // the row's `.meta`, so it lines up with the other chips instead of covering them.
    let note = maud::html! { (note) }.into_string();
    markup
        .replacen(
            "<li ",
            &format!("<li data-due=\"{}\" ", note.replace('"', "")),
            1,
        )
        .replacen(
            "<span class=\"meta\">",
            &format!("<span class=\"meta\"><span class=\"chip chip-due\">{note}</span>"),
            1,
        )
}

fn section(sec: &Sec, now: i64) -> Markup {
    let shown = sec.rows.len();
    html! {
        section.quad data-quad=(sec.key) aria-label=(sec.title) {
            header.quad-head {
                (icon(sec.icon))
                h2 { (sec.title) " " span.list-n { (sec.total) } }
                @if let Some(open) = sec.open {
                    button.btn.btn-ghost.btn-sm.quad-open type="button" hx-get=(open) hx-target="#list" { "Open" }
                }
            }
            ul.quad-list {
                @if sec.notes.is_empty() {
                    (templates::list_items(&sec.rows, "", false, now))
                } @else {
                    @for r in &sec.rows {
                        @let one = templates::list_items(std::slice::from_ref(r), "", false, now).into_string();
                        @let note = sec.notes.iter().find(|(id, _)| *id == r.0.gm_thrid).map(|(_, n)| n.as_str()).unwrap_or("");
                        (maud::PreEscaped(note_row(one, note)))
                    }
                }
            }
            @if let (Some(open), true) = (sec.open, sec.total > shown) {
                button.quad-more type="button" hx-get=(open) hx-target="#list" { "All " (sec.total) }
            }
        }
    }
}

pub fn page(day: &Day, now: i64) -> Markup {
    let n: usize = day.secs.iter().map(|s| s.total).sum::<usize>() + day.agenda.len();
    let problems = day.send_failed > 0 || day.sync_problems > 0;
    html! {
        header.list-head.ov-head.today-head {
            div {
                h1 { "Today" }
                p.muted data-today=(day.date) {
                    (date_label(&day.date))
                    @for s in std::iter::once(("Agenda", day.agenda.len())).chain(day.secs.iter().map(|s| (s.title, s.total))) {
                        @if s.1 > 0 { " \u{b7} " (s.1) " " (s.0.to_lowercase()) }
                    }
                }
            }
        }
        @if n == 0 && !problems {
            (empty::view("today", "calendar", "Nothing needs you today", "No events, no reminders, nothing waiting on you."))
        } @else {
            div.overview.today {
                @if !day.agenda.is_empty() {
                    section.today-agenda aria-label="Agenda" {
                        header.quad-head { (icon("calendar")) h2 { "Agenda " span.list-n { (day.agenda.len()) } } }
                        ul.agenda-list {
                            @for e in &day.agenda {
                                li { a href={"#calendar?v=day&d=" (e.day)} hx-get={"/calendar?v=day&d=" (e.day)} hx-target="#list" {
                                    span.agenda-when { (e.when) } span.agenda-what { (e.summary) }
                                } }
                            }
                        }
                    }
                }
                @for s in &day.secs { (section(s, now)) }
                @if problems {
                    section.today-problems aria-label="Problems" {
                        header.quad-head { (icon("flag")) h2 { "Problems" } }
                        ul.agenda-list {
                            @if day.send_failed > 0 {
                                li { a href="#" hx-get="/outbox/scheduled" hx-target="#pane" { (day.send_failed) " failed " @if day.send_failed == 1 { "send" } @else { "sends" } } }
                            }
                            @if day.sync_problems > 0 {
                                li { a href="#" hx-get="/sync/problems" hx-target="#pane" { (day.sync_problems) " sync " @if day.sync_problems == 1 { "problem" } @else { "problems" } } }
                            }
                        }
                    }
                }
            }
        }
    }
}

async fn today_view(State(s): State<AppState>, Query(q): Query<TodayQuery>) -> AppResult<Markup> {
    let tzo = clamp_tzo(q.tzo.as_deref());
    let now = now_unix();
    let me = my_addrs(&s);
    let mut day = s.db.call(move |c| load(c, &me, now, tzo)).await?;
    day.agenda = agenda(&s, now, tzo).await;
    Ok(page(&day, now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_follow_the_browser_offset() {
        let now = 1_700_000_000; // 2023-11-14 22:13:20 UTC
        assert_eq!(day_bounds(now, 0).0, 1_699_920_000);
        // UTC+2 (tzo -120): already the 15th locally.
        assert_eq!(
            day_bounds(now, -120),
            (1_700_006_400 - 7_200, 1_700_092_800 - 7_200)
        );
        // UTC-5 (tzo 300): still the 14th, which started 05:00 UTC.
        assert_eq!(day_bounds(now, 300).0, 1_699_920_000 + 5 * 3600);
    }

    #[test]
    fn date_label_names_the_weekday() {
        assert_eq!(date_label("2026-12-08"), "Tuesday 8 December");
        assert_eq!(date_label("1970-01-01"), "Thursday 1 January");
        assert_eq!(date_label("x"), "x");
    }
}
