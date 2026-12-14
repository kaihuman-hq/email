//! Markup for the Phase 3 fragments (AI panel, RSVP cards, agenda strip).
//! Kept minimal and semantic; classes are hooks for the stylesheet.

use maud::{Markup, html};
use serde_json::Value;

use super::templates;
use crate::calendar::AgendaEvent;
use crate::ics::Invite;
use crate::triage::ai::TriageSuggestion;

/// Nothing to show (feature off / no data). HTMX swaps it in as empty.
pub fn empty() -> Markup {
    html! {}
}

/// `GET /threads/:id/ai`: assistant panel for the thread view.
pub fn ai_panel(
    gm_thrid: i64,
    screener: bool,
    suggestion: Option<&TriageSuggestion>,
    extraction: Option<&Value>,
) -> Markup {
    html! {
        section.ai-panel aria-label="Assistant" data-thread=(gm_thrid) {
            @if screener {
                @match suggestion {
                    Some(s) => (triage_hint(gm_thrid, s)),
                    None => button.btn.btn-sm.btn-ghost.ai-action type="button"
                        hx-post={"/threads/" (gm_thrid) "/ai/triage"} hx-swap="outerHTML" {
                        "Suggest where this goes"
                    },
                }
            }
            @match extraction {
                Some(v) => (extraction_view(v)),
                None => button.btn.btn-sm.btn-ghost.ai-action type="button"
                    hx-post={"/threads/" (gm_thrid) "/ai/extract"} hx-swap="outerHTML" {
                    "Summarize"
                },
            }
            div.ai-draft-slot {
                button.btn.btn-sm.btn-ghost.ai-action type="button"
                    hx-post={"/threads/" (gm_thrid) "/ai/draft"} hx-swap="outerHTML" {
                    "Draft a reply"
                }
            }
        }
    }
}

/// Screener suggestion with a one-click "allow into" (posts to `/screener/decide`).
pub fn triage_hint(gm_thrid: i64, s: &TriageSuggestion) -> Markup {
    let Some(c) = s.container() else {
        return empty();
    };
    html! {
        div.ai-triage data-container=(c.as_str()) {
            span.ai-label { "Suggested: " }
            strong { (templates::label(c)) }
            @if !s.reason.is_empty() { span.ai-reason { " · " (s.reason) } }
            form.decide hx-post="/screener/decide" hx-swap="none" {
                input type="hidden" name="gm_thrid" value=(gm_thrid);
                input type="hidden" name="target" value=(c.as_str());
                @if c == crate::db::Container::Done {
                    button.btn.btn-ghost name="action" value="block" { "Block sender" }
                } @else {
                    button.btn.btn-primary name="action" value="allow" {
                        "Allow into " (templates::label(c))
                    }
                }
            }
        }
    }
}

/// Structured extraction (also what kaihuman receives as `extracted`).
pub fn extraction_view(v: &Value) -> Markup {
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
    let items: Vec<&str> = v
        .get("action_items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    html! {
        div.ai-extract {
            p.ai-summary {
                @if !s("type").is_empty() { span.ai-type { (s("type")) } " " }
                (s("summary"))
            }
            @if !s("due_date").is_empty() || !s("amount").is_empty() {
                dl.ai-facts {
                    @if !s("due_date").is_empty() { dt { "Due" } dd { time datetime=(s("due_date")) { (s("due_date")) } } }
                    @if !s("amount").is_empty() { dt { "Amount" } dd { (s("amount")) } }
                }
            }
            @if !items.is_empty() {
                ul.ai-actions { @for i in items { li { (i) } } }
            }
        }
    }
}

/// Draft reply: a `body` textarea matching the composer's, so it can replace
/// the composer textarea (`hx-target`) or stand alone in the panel.
pub fn draft(gm_thrid: i64, text: &str) -> Markup {
    html! {
        div.ai-draft {
            textarea name="body" rows="14" aria-label="Draft reply" data-island="composer" { (text) }
            div.ai-draft-foot {
                button.btn.btn-primary type="button" hx-post={"/threads/" (gm_thrid) "/ai/reply"}
                    hx-target="#pane" { "Reply with this draft" }
                button.btn.btn-ghost type="button"
                    hx-post={"/threads/" (gm_thrid) "/ai/draft?fresh=1"} hx-target="closest .ai-draft"
                    hx-swap="outerHTML" { "Try again" }
            }
        }
    }
}

/// Inline error for an AI action (keeps the panel usable).
pub fn ai_error(msg: &str) -> Markup {
    html! { p.ai-error role="status" { (msg) } }
}

/// `GET /threads/:id/invites`: one RSVP card per stored invite.
pub fn invite_cards(cards: &[(i64, Invite, Option<String>, String)]) -> Markup {
    html! {
        @for (id, inv, rsvp, sender) in cards { (invite_card(*id, inv, rsvp.as_deref(), sender)) }
    }
}

/// Organizer differs from the message sender (case-insensitive): a spoofing hint.
fn organizer_mismatch(inv: &Invite, sender: &str) -> bool {
    inv.organizer
        .as_deref()
        .is_some_and(|o| !o.trim().eq_ignore_ascii_case(sender.trim()))
}

pub fn invite_card(gm_msgid: i64, inv: &Invite, rsvp: Option<&str>, sender: &str) -> Markup {
    let title = if inv.summary.is_empty() {
        "(no title)"
    } else {
        inv.summary.as_str()
    };
    html! {
        article.invite data-method=(inv.method.to_ascii_lowercase()) data-msgid=(gm_msgid) {
            header {
                span.invite-kind { (method_label(&inv.method)) }
                h2 { (title) }
            }
            p.invite-when {
                (inv.start)
                @if !inv.end.is_empty() { " – " (inv.end) }
            }
            @if !inv.location.is_empty() { p.invite-where { (inv.location) } }
            @if let Some(o) = &inv.organizer {
                p.invite-organizer { "Organizer: "
                    @if inv.organizer_name.is_empty() { (o) } @else { (inv.organizer_name) " <" (o) ">" }
                }
            }
            @if organizer_mismatch(inv, sender) {
                p.invite-warn role="alert" {
                    "Warning: this invite was sent by " strong { (sender) }
                    " but the organizer is a different address. Your answer goes to the organizer."
                }
            }
            @if !inv.attendees.is_empty() {
                p.invite-guests { (inv.attendees.len()) @if inv.attendees.len() == 1 { " guest" } @else { " guests" } }
            }
            @if let Some(d) = invite_day(inv) {
                p.invite-cal {
                    a.invite-cal-link href=(day_href(d)) data-ical-uid=(inv.uid) { "Show in calendar" }
                }
            }
            @if inv.is_request() {
                @if let Some(r) = rsvp { p.invite-rsvp { "You replied: " strong { (rsvp_label(r)) } } }
                form.invite-actions hx-post={"/invites/" (gm_msgid) "/rsvp"}
                    hx-target="closest article" hx-swap="outerHTML" {
                    @for (v, l) in [("accepted", "Accept"), ("tentative", "Maybe"), ("declined", "Decline")] {
                        button.btn.btn-sm name="answer" value=(v) aria-pressed=(rsvp == Some(v)) { (l) }
                    }
                }
            }
        }
    }
}

/// `YYYY-MM-DD` the invite starts on (as displayed), when it has one.
fn invite_day(inv: &Invite) -> Option<&str> {
    let d = inv.start.get(..10)?;
    ymd(d).filter(|_| d.as_bytes()[4] == b'-').map(|_| d)
}

fn method_label(m: &str) -> &'static str {
    match m {
        "REQUEST" => "Invitation",
        "CANCEL" => "Cancelled",
        "REPLY" => "RSVP",
        "COUNTER" => "Counter-proposal",
        _ => "Event",
    }
}

fn rsvp_label(r: &str) -> &'static str {
    match r {
        "accepted" => "Accepted",
        "tentative" => "Maybe",
        "declined" => "Declined",
        _ => "Unknown",
    }
}

/// RSVP card after sending, plus the undo toast (out-of-band into `#toast-root`).
pub fn rsvp_sent(
    gm_msgid: i64,
    inv: &Invite,
    rsvp: &str,
    sender: &str,
    outbox_id: &str,
    secs: i64,
) -> Markup {
    html! {
        (invite_card(gm_msgid, inv, Some(rsvp), sender))
        div #toast-root hx-swap-oob="innerHTML" { (templates::toast(outbox_id, secs)) }
    }
}

/// The `rsvp_sent` card as a response; when the answer moved the thread (`(thrid, from)`) it
/// carries `HX-Trigger: {"rsvp-moved":{"thrid":..,"from":..,"answer":..}}` (toast with Undo,
/// reader advances).
pub fn rsvp_sent_response(
    card: Markup,
    answer: &str,
    moved: Option<(i64, crate::db::Container)>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let mut r = card.into_response();
    if let Some((thrid, from)) = moved
        && let Ok(v) = axum::http::HeaderValue::from_str(&crate::workflow::rsvp_done::hx_trigger(
            thrid, from, answer,
        ))
    {
        r.headers_mut().insert("hx-trigger", v);
    }
    r
}

/// `GET /agenda`: read-only strip for the next days, grouped by day.
pub fn agenda(events: &[AgendaEvent], days: u32, today: &str) -> Markup {
    let mut groups: Vec<(&str, Vec<&AgendaEvent>)> = Vec::new();
    for e in events {
        match groups.last_mut() {
            Some((d, list)) if *d == e.day => list.push(e),
            _ => groups.push((e.day.as_str(), vec![e])),
        }
    }
    html! {
        aside.agenda aria-label="Agenda" data-today=(today) {
            h2.agenda-title { "Next " (days) " days" }
            @if groups.is_empty() {
                p.agenda-empty { "Nothing scheduled." }
            }
            @for (day, list) in &groups {
                section.agenda-day data-day=(day) {
                    h3 { a.day-link href=(day_href(day)) { (day_label(day, today)) } }
                    ul {
                        @for e in list {
                            li.agenda-event.all-day[e.start.is_none()] {
                                span.agenda-time {
                                    @match (&e.start, &e.end) {
                                        (Some(s), Some(t)) => { (s) "–" (t) },
                                        (Some(s), None) => (s),
                                        _ => "All day",
                                    }
                                }
                                a.agenda-summary title=(e.summary) href=(day_href(day))
                                    data-ev=[(!e.id.is_empty()).then_some(e.id.as_str())] { (e.summary) }
                                @if !e.location.is_empty() { span.agenda-where { (e.location) } }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Calendar view link for one day (`YYYY-MM-DD`); the hash is read by the calendar view.
fn day_href(day: &str) -> String {
    format!("#calendar?v=day&d={day}")
}

/// Agenda could not be loaded (kept quiet: the strip is optional).
pub fn agenda_error() -> Markup {
    html! { aside.agenda.agenda-unavailable aria-label="Agenda" { p.muted { "Calendar unavailable." } } }
}

/// `Today`, `Tomorrow` or `Wed 3 Dec` for `YYYY-MM-DD`.
pub fn day_label(day: &str, today: &str) -> String {
    let Some(d) = ymd(day) else {
        return day.to_string();
    };
    let n = days_from_civil(d);
    if let Some(t) = ymd(today) {
        match n - days_from_civil(t) {
            0 => return "Today".into(),
            1 => return "Tomorrow".into(),
            _ => {}
        }
    }
    const WD: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MO: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{} {} {}",
        WD[n.rem_euclid(7) as usize],
        d.2,
        MO[(d.1 - 1) as usize]
    )
}

fn ymd(s: &str) -> Option<(i64, i64, i64)> {
    let mut it = s.get(..10)?.split('-');
    let y = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.parse().ok()?;
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some((y, m, d))
}

/// Days since 1970-01-01 (H. Hinnant).
fn days_from_civil((y, m, d): (i64, i64, i64)) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_labels() {
        assert_eq!(day_label("2026-12-01", "2026-12-01"), "Today");
        assert_eq!(day_label("2026-12-02", "2026-12-01"), "Tomorrow");
        assert_eq!(day_label("2026-12-03", "2026-12-01"), "Thu 3 Dec");
        assert_eq!(day_label("1970-01-01", "2026-12-01"), "Thu 1 Jan");
        assert_eq!(day_label("bogus", "2026-12-01"), "bogus");
    }

    #[test]
    fn agenda_groups_by_day() {
        let ev = |day: &str, start: Option<&str>, s: &str| AgendaEvent {
            id: String::new(),
            summary: s.into(),
            day: day.into(),
            start: start.map(String::from),
            end: None,
            location: String::new(),
            html_link: String::new(),
        };
        let html = agenda(
            &[
                ev("2026-12-01", None, "Holiday"),
                ev("2026-12-01", Some("09:00"), "Standup"),
                ev("2026-12-02", Some("10:00"), "<b>x</b>"),
            ],
            7,
            "2026-12-01",
        )
        .into_string();
        assert_eq!(html.matches("agenda-day").count(), 2);
        assert!(html.contains("Today") && html.contains("Tomorrow"));
        assert!(html.contains("All day"));
        assert!(html.contains("&lt;b&gt;x"), "escaped: {html}");
        assert!(
            agenda(&[], 7, "2026-12-01")
                .into_string()
                .contains("Nothing scheduled")
        );
    }

    #[test]
    fn invite_card_links_to_the_calendar_day() {
        let ics = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:ev1@x.com\r\n\
DTSTART:20261215T100000Z\r\nDTEND:20261215T110000Z\r\nORGANIZER:mailto:a@x.com\r\n\
SUMMARY:Planning\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let inv = crate::ics::parse(ics).unwrap();
        let html = invite_card(1, &inv, None, "a@x.com").into_string();
        assert!(html.contains("Show in calendar"), "{html}");
        assert!(
            html.contains(r##"href="#calendar?v=day&amp;d=2026-12-15""##),
            "{html}"
        );
        assert!(html.contains(r#"data-ical-uid="ev1@x.com""#), "{html}");
        let mut no_date = inv.clone();
        no_date.start = "soon".into();
        assert!(
            !invite_card(1, &no_date, None, "a@x.com")
                .into_string()
                .contains("Show in calendar")
        );
    }

    #[test]
    fn agenda_links_days_and_events() {
        let e = AgendaEvent {
            id: "a1".into(),
            summary: "Standup".into(),
            day: "2026-12-01".into(),
            start: Some("09:00".into()),
            end: None,
            location: String::new(),
            html_link: "https://calendar.google.com/x".into(),
        };
        let html = agenda(&[e], 7, "2026-12-01").into_string();
        assert!(
            html.contains(r##"href="#calendar?v=day&amp;d=2026-12-01""##),
            "{html}"
        );
        assert!(html.contains(r#"data-today="2026-12-01""#));
    }
}
