//! Calendar invites in mail list rows: what the newest message's `.ics` means for a row
//! (pure, tested here) and the chip / answer buttons it renders.

use maud::{Markup, html};

use super::icon;
use crate::ics::{Invite, PartStat};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InviteKind {
    /// `METHOD:REQUEST`, sequence 0.
    Invite,
    /// `METHOD:REQUEST`, sequence above 0.
    Update,
    Cancelled,
    /// An attendee's answer to somebody's invite.
    Reply,
}

impl InviteKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Invite => "invite",
            Self::Update => "update",
            Self::Cancelled => "cancelled",
            Self::Reply => "reply",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Invite => "Invite",
            Self::Update => "Updated",
            Self::Cancelled => "Cancelled",
            Self::Reply => "Reply",
        }
    }
}

/// Row summary of the invite in a thread's newest message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowInvite {
    pub gm_msgid: i64,
    pub kind: InviteKind,
    pub uid: String,
    /// Server-formatted fallback ("Thu 10 Dec 14:00", all-day "Thu 10 Dec"); empty when unknown.
    pub when_text: String,
    /// ISO start (`2026-12-10T14:00`, `Z` suffix for UTC, date only for all-day).
    pub when_iso: String,
    /// My answer: stored RSVP, else my own PARTSTAT from the `.ics`.
    pub rsvp: Option<PartStat>,
    /// A REPLY's attendee answer.
    pub reply: Option<PartStat>,
    /// The invite can be answered (`METHOD:REQUEST`).
    pub answerable: bool,
    /// Google Calendar event with this UID, when the account is connected and it is cached.
    pub cal_event_id: Option<String>,
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];

/// `Invite::start` (`2026-12-15`, `2026-12-15 10:00`, `… UTC`, `… (Europe/Prague)`) to
/// (text, iso). The wall time is shown as given; no zone conversion on the server.
pub fn when_of(start: &str) -> Option<(String, String)> {
    let b = start.as_bytes();
    let digits =
        |r: std::ops::Range<usize>| b.get(r).is_some_and(|s| s.iter().all(u8::is_ascii_digit));
    if !(digits(0..4)
        && b.get(4) == Some(&b'-')
        && digits(5..7)
        && b.get(7) == Some(&b'-')
        && digits(8..10))
    {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (
        start[..4].parse().ok()?,
        start[5..7].parse().ok()?,
        start[8..10].parse().ok()?,
    );
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let wd = WEEKDAYS[crate::calendar::days_from_civil(y, m, d).rem_euclid(7) as usize];
    let day = format!("{wd} {d} {}", MONTHS[(m - 1) as usize]);
    let timed =
        b.get(10) == Some(&b' ') && digits(11..13) && b.get(13) == Some(&b':') && digits(14..16);
    if !timed {
        return Some((day, start[..10].to_string()));
    }
    let hm = &start[11..16];
    let z = if start[16..].trim_start().starts_with("UTC") {
        "Z"
    } else {
        ""
    };
    Some((format!("{day} {hm}"), format!("{}T{hm}{z}", &start[..10])))
}

impl RowInvite {
    /// `own_partstat`: my attendee entry's PARTSTAT in the `.ics`, if I am listed.
    pub fn from_ics(
        gm_msgid: i64,
        inv: &Invite,
        stored_rsvp: Option<&str>,
        me: &[String],
    ) -> Option<Self> {
        let kind = match inv.method.as_str() {
            "REQUEST" if inv.sequence > 0 => InviteKind::Update,
            "REQUEST" => InviteKind::Invite,
            "CANCEL" => InviteKind::Cancelled,
            "REPLY" => InviteKind::Reply,
            _ => return None,
        };
        let (when_text, when_iso) = when_of(&inv.start).unwrap_or_default();
        let own = inv
            .attendees
            .iter()
            .find(|a| me.iter().any(|m| m.eq_ignore_ascii_case(&a.email)));
        let rsvp = stored_rsvp
            .and_then(PartStat::parse)
            .or_else(|| own.and_then(|a| PartStat::parse(&a.partstat)));
        let reply = (kind == InviteKind::Reply)
            .then(|| {
                inv.attendees
                    .first()
                    .and_then(|a| PartStat::parse(&a.partstat))
            })
            .flatten();
        Some(Self {
            gm_msgid,
            kind,
            uid: inv.uid.clone(),
            when_text,
            when_iso,
            rsvp: (kind != InviteKind::Reply).then_some(rsvp).flatten(),
            reply,
            answerable: inv.is_request(),
            cal_event_id: None,
        })
    }
}

/// "Going" / "Maybe" / "Not going".
pub fn rsvp_text(p: PartStat) -> &'static str {
    match p {
        PartStat::Accepted => "Going",
        PartStat::Tentative => "Maybe",
        PartStat::Declined => "Not going",
    }
}

/// The chip, first in a row's `.meta`.
pub fn chip(i: &RowInvite) -> Markup {
    let shown = i.reply.or(i.rsvp);
    html! {
        span.chip.chip-invite data-kind=(i.kind.as_str()) data-rsvp=[shown.map(PartStat::as_str)] {
            (icon("calendar"))
            (i.kind.label())
            @if i.kind == InviteKind::Reply {
                @if let Some(p) = i.reply { " · " (p.label()) }
            } @else if !i.when_text.is_empty() {
                " · " time datetime=(i.when_iso) { (i.when_text) }
            }
            @if i.kind != InviteKind::Reply && let Some(p) = i.rsvp {
                " " span.rsvp-state { (rsvp_text(p)) }
            }
        }
    }
}

/// Which overlay set an invite row shows first: `Some("cal")` (calendar buttons) for an invite
/// that still awaits an answer, `Some("mail")` when answered or cancelled, `None` when the row
/// has no calendar buttons at all (replies, unanswerable, cancelled and not in the calendar).
pub fn overlay_set(i: &RowInvite) -> Option<&'static str> {
    if i.kind == InviteKind::Reply {
        return None;
    }
    match i.kind {
        InviteKind::Cancelled => i.cal_event_id.is_some().then_some("mail"),
        _ if !i.answerable => None,
        _ => Some(if i.rsvp.is_some() { "mail" } else { "cal" }),
    }
}

/// Calendar buttons of the hover overlay (same `.act` squares as the mail ones) plus the toggle
/// that swaps to the mail set. `data-msgid` / `data-uid` / `data-cal-id` ride on the group.
pub fn rsvp_buttons(i: &RowInvite) -> Markup {
    let answers: [(&str, &str, &str, &str, PartStat); 3] = [
        (
            "accepted",
            "Accept (Shift Y)",
            "Accept invite",
            "check",
            PartStat::Accepted,
        ),
        (
            "tentative",
            "Maybe (Shift T)",
            "Answer maybe",
            "clock",
            PartStat::Tentative,
        ),
        (
            "declined",
            "Decline (Shift N)",
            "Decline invite",
            "x",
            PartStat::Declined,
        ),
    ];
    html! {
        span.set-cal data-msgid=(i.gm_msgid) data-uid=(i.uid) data-cal-id=[i.cal_event_id.as_deref()] {
            @if i.kind == InviteKind::Cancelled {
                button.act.rsvp type="button" data-act-rsvp="remove" title="Remove from calendar" aria-label="Remove from calendar" { (icon("trash")) }
            } @else {
                @for (key, tip, label, ic, p) in answers {
                    button.act.rsvp type="button" data-answer=(key) title=(tip) aria-label=(label)
                        aria-pressed=(if i.rsvp == Some(p) { "true" } else { "false" }) { (icon(ic)) }
                }
            }
            button.act.set-toggle type="button" data-set-toggle="mail" title="Mail actions (Shift C)" aria-label="Mail actions" { (icon("mail")) }
        }
    }
}

/// The toggle shown in the mail set: back to the calendar buttons. Carries the answer so the
/// state stays visible when the overlay covers the chip.
pub fn calendar_toggle(i: &RowInvite) -> Markup {
    html! {
        button.act.set-toggle type="button" data-set-toggle="cal" data-rsvp=[i.rsvp.map(PartStat::as_str)]
            title="Calendar actions (Shift C)" aria-label="Calendar actions" { (icon("calendar")) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ics;

    fn ics_text(method: &str, seq: i64, start: &str, attendee: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nMETHOD:{method}\r\nBEGIN:VEVENT\r\nUID:u1@x.example\r\n{start}\r\n\
ORGANIZER;CN=Org:mailto:org@x.example\r\n{attendee}\r\nSEQUENCE:{seq}\r\nSUMMARY:Sync\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    const ME: &str = "ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:me@a.com";

    fn row(method: &str, seq: i64, attendee: &str, rsvp: Option<&str>) -> RowInvite {
        let t = ics_text(method, seq, "DTSTART:20261210T140000Z", attendee);
        let inv = ics::parse(&t).unwrap();
        RowInvite::from_ics(5, &inv, rsvp, &["me@a.com".to_string()]).unwrap()
    }

    #[test]
    fn kinds() {
        assert_eq!(row("REQUEST", 0, ME, None).kind, InviteKind::Invite);
        assert_eq!(row("REQUEST", 2, ME, None).kind, InviteKind::Update);
        let c = row("CANCEL", 1, ME, None);
        assert_eq!(c.kind, InviteKind::Cancelled);
        assert!(!c.answerable);
        let r = row(
            "REPLY",
            0,
            "ATTENDEE;PARTSTAT=ACCEPTED:mailto:bob@x.example",
            None,
        );
        assert_eq!(
            (r.kind, r.reply, r.rsvp),
            (InviteKind::Reply, Some(PartStat::Accepted), None)
        );
        let t = ics_text("PUBLISH", 0, "DTSTART:20261210T140000Z", ME);
        assert!(RowInvite::from_ics(1, &ics::parse(&t).unwrap(), None, &[]).is_none());
    }

    #[test]
    fn when_and_rsvp() {
        let r = row("REQUEST", 0, ME, None);
        assert_eq!(
            (r.when_text.as_str(), r.when_iso.as_str()),
            ("Thu 10 Dec 14:00", "2026-12-10T14:00Z")
        );
        assert!(r.answerable && r.rsvp.is_none());
        // Own PARTSTAT from the .ics, stored answer wins.
        let acc = "ATTENDEE;PARTSTAT=ACCEPTED:mailto:ME@a.com";
        assert_eq!(row("REQUEST", 0, acc, None).rsvp, Some(PartStat::Accepted));
        assert_eq!(
            row("REQUEST", 0, acc, Some("declined")).rsvp,
            Some(PartStat::Declined)
        );
        assert_eq!(
            when_of("2026-12-10").unwrap(),
            ("Thu 10 Dec".into(), "2026-12-10".into())
        );
        assert_eq!(
            when_of("2026-12-15 10:00 (Europe/Prague)").unwrap(),
            ("Tue 15 Dec 10:00".into(), "2026-12-15T10:00".into())
        );
        assert!(when_of("soon").is_none());
    }

    #[test]
    fn markup() {
        let mut r = row("REQUEST", 0, ME, Some("tentative"));
        let h = chip(&r).into_string();
        assert!(
            h.contains(r#"data-kind="invite""#) && h.contains(r#"data-rsvp="tentative""#),
            "{h}"
        );
        assert!(
            h.contains("Invite · ") && h.contains("rsvp-state\">Maybe"),
            "{h}"
        );
        let b = rsvp_buttons(&r).into_string();
        assert_eq!(b.matches("data-answer=").count(), 3, "{b}");
        assert!(b.contains(r#"data-answer="tentative""#) && b.contains(r#"aria-pressed="true""#));
        assert!(b.contains(r#"data-set-toggle="mail""#) && b.contains("Mail actions"));
        assert!(
            calendar_toggle(&r)
                .into_string()
                .contains(r#"data-rsvp="tentative""#)
        );
        assert_eq!(overlay_set(&r), Some("mail"));
        r.rsvp = None;
        assert_eq!(overlay_set(&r), Some("cal"));
        r.kind = InviteKind::Cancelled;
        r.answerable = false;
        assert_eq!(overlay_set(&r), None);
        r.cal_event_id = Some("ev1".into());
        assert_eq!(overlay_set(&r), Some("mail"));
        let b = rsvp_buttons(&r).into_string();
        assert!(
            b.contains(r#"data-act-rsvp="remove""#) && b.contains(r#"data-cal-id="ev1""#),
            "{b}"
        );
        assert_eq!(b.matches("data-answer=").count(), 0);
        let rep = row(
            "REPLY",
            0,
            "ATTENDEE;PARTSTAT=ACCEPTED:mailto:bob@x.example",
            None,
        );
        assert!(chip(&rep).into_string().contains("Reply · Accepted"));
        assert_eq!(overlay_set(&rep), None);
    }
}
