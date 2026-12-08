//! Inline `.ics` invites + RSVP replies (spec §7.6 v1).
//!
//! Ingestion stores the first `text/calendar` part of a message in
//! `message_ics`; the thread view renders an RSVP card from it, and an answer
//! is sent as a `METHOD:REPLY` calendar attachment through the outbox (so the
//! normal `EmailSender` routing, undo window and Sent APPEND apply).

use rusqlite::{Connection, OptionalExtension, params};

use crate::config::Config;
use crate::db::threads::MessageRow;
use crate::db::{DbResult, now_unix};
use crate::sender::{Attachment, OutgoingEmail, generate_message_id};

/// Attendee answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartStat {
    Accepted,
    Tentative,
    Declined,
}

impl PartStat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Tentative => "tentative",
            Self::Declined => "declined",
        }
    }
    fn ics(self) -> &'static str {
        match self {
            Self::Accepted => "ACCEPTED",
            Self::Tentative => "TENTATIVE",
            Self::Declined => "DECLINED",
        }
    }
    /// Subject prefix, as calendar clients write it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Accepted => "Accepted",
            Self::Tentative => "Tentative",
            Self::Declined => "Declined",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "accepted" | "accept" | "yes" => Some(Self::Accepted),
            "tentative" | "maybe" => Some(Self::Tentative),
            "declined" | "decline" | "no" => Some(Self::Declined),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attendee {
    pub email: String,
    pub name: String,
    pub partstat: String,
}

/// The first VEVENT of a calendar object, plus what a REPLY must echo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Invite {
    /// `REQUEST`, `CANCEL`, `REPLY`, … (`PUBLISH` when absent).
    pub method: String,
    pub uid: String,
    pub summary: String,
    pub location: String,
    pub description: String,
    pub organizer: Option<String>,
    pub organizer_name: String,
    pub start: String,
    pub end: String,
    pub sequence: i64,
    pub attendees: Vec<Attendee>,
    /// Raw (unfolded) lines echoed into the reply.
    raw_dtstart: Option<String>,
    raw_dtend: Option<String>,
    raw_organizer: Option<String>,
    raw_recurrence_id: Option<String>,
    raw_timezones: Vec<String>,
}

impl Invite {
    /// An invite the user can answer.
    pub fn is_request(&self) -> bool {
        self.method == "REQUEST" && !self.uid.is_empty() && self.organizer.is_some()
    }
}

pub(crate) struct Prop<'a> {
    pub(crate) name: String,
    pub(crate) params: Vec<(String, String)>,
    pub(crate) value: &'a str,
}

impl Prop<'_> {
    pub(crate) fn param(&self, key: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
}

/// RFC 5545 §3.1 unfolding.
pub(crate) fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(rest) = line.strip_prefix([' ', '\t'])
            && let Some(last) = out.last_mut()
        {
            last.push_str(rest);
            continue;
        }
        if !line.is_empty() {
            out.push(line.to_string());
        }
    }
    out
}

/// `NAME;P=V;Q="a:b":value` → parts (colons inside quotes do not split).
pub(crate) fn parse_line(line: &str) -> Option<Prop<'_>> {
    let mut in_q = false;
    let mut colon = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_q = !in_q,
            ':' if !in_q => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let head = &line[..colon];
    let mut parts = Vec::new();
    let (mut start, mut in_q) = (0, false);
    for (i, c) in head.char_indices() {
        match c {
            '"' => in_q = !in_q,
            ';' if !in_q => {
                parts.push(&head[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&head[start..]);
    let name = parts.first()?.trim().to_ascii_uppercase();
    let params = parts[1..]
        .iter()
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| {
            (
                k.trim().to_ascii_uppercase(),
                v.trim_matches('"').to_string(),
            )
        })
        .collect();
    Some(Prop {
        name,
        params,
        value: &line[colon + 1..],
    })
}

pub(crate) fn unescape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

fn escape(v: &str) -> String {
    v.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\n', "\\n")
        .replace('\r', "")
}

fn mailto(v: &str) -> String {
    let v = v.trim();
    let v = if v.len() >= 7 && v[..7].eq_ignore_ascii_case("mailto:") {
        &v[7..]
    } else {
        v
    };
    v.to_ascii_lowercase()
}

/// `20261215T100000Z` → `2026-12-15 10:00 UTC`; with TZID → `… (Europe/Prague)`;
/// `VALUE=DATE` → `2026-12-15`.
fn display_time(p: &Prop<'_>) -> String {
    let v = p.value.trim();
    let b = v.as_bytes();
    if v.len() < 8 || !b[..8].iter().all(u8::is_ascii_digit) {
        return v.to_string();
    }
    let date = format!("{}-{}-{}", &v[..4], &v[4..6], &v[6..8]);
    if v.len() < 13 || b[8] != b'T' || !b[9..13].iter().all(u8::is_ascii_digit) {
        return date;
    }
    let time = format!("{}:{}", &v[9..11], &v[11..13]);
    if v.ends_with('Z') {
        format!("{date} {time} UTC")
    } else if let Some(tz) = p.param("TZID") {
        format!("{date} {time} ({tz})")
    } else {
        format!("{date} {time}")
    }
}

/// Parse the first VEVENT of `text`. `None` when there is none.
pub fn parse(text: &str) -> Option<Invite> {
    let mut inv = Invite {
        method: "PUBLISH".into(),
        ..Default::default()
    };
    let mut depth_event = false;
    let mut seen_event = false;
    // Nesting inside the VEVENT (VALARM, …): their properties are not the event's.
    let mut sub = 0usize;
    let mut tz: Option<Vec<String>> = None;
    for line in unfold(text) {
        let Some(p) = parse_line(&line) else { continue };
        let value_up = p.value.trim().to_ascii_uppercase();
        if let Some(buf) = tz.as_mut() {
            buf.push(line.clone());
            if p.name == "END" && value_up == "VTIMEZONE" {
                inv.raw_timezones.push(buf.join("\r\n"));
                tz = None;
            }
            continue;
        }
        if depth_event {
            match p.name.as_str() {
                "BEGIN" => {
                    sub += 1;
                    continue;
                }
                "END" if sub > 0 => {
                    sub -= 1;
                    continue;
                }
                _ if sub > 0 => continue,
                _ => {}
            }
        }
        match (p.name.as_str(), depth_event) {
            ("BEGIN", false) if value_up == "VTIMEZONE" => tz = Some(vec![line.clone()]),
            ("BEGIN", false) if value_up == "VEVENT" && !seen_event => depth_event = true,
            ("END", true) if value_up == "VEVENT" => {
                depth_event = false;
                seen_event = true;
            }
            ("METHOD", false) => inv.method = value_up,
            (_, false) => {}
            ("UID", true) => inv.uid = p.value.trim().to_string(),
            ("SUMMARY", true) => inv.summary = unescape(p.value),
            ("LOCATION", true) => inv.location = unescape(p.value),
            ("DESCRIPTION", true) => inv.description = unescape(p.value),
            ("SEQUENCE", true) => inv.sequence = p.value.trim().parse().unwrap_or(0),
            ("DTSTART", true) => {
                inv.start = display_time(&p);
                inv.raw_dtstart = Some(line.clone());
            }
            ("DTEND", true) => {
                inv.end = display_time(&p);
                inv.raw_dtend = Some(line.clone());
            }
            ("RECURRENCE-ID", true) => inv.raw_recurrence_id = Some(line.clone()),
            ("ORGANIZER", true) => {
                inv.organizer = Some(mailto(p.value)).filter(|a| a.contains('@'));
                inv.organizer_name = p.param("CN").unwrap_or_default().to_string();
                inv.raw_organizer = Some(line.clone());
            }
            ("ATTENDEE", true) => inv.attendees.push(Attendee {
                email: mailto(p.value),
                name: p.param("CN").unwrap_or_default().to_string(),
                partstat: p
                    .param("PARTSTAT")
                    .unwrap_or("NEEDS-ACTION")
                    .to_ascii_uppercase(),
            }),
            _ => {}
        }
    }
    seen_event.then_some(inv)
}

/// Fold to 75 octets per line (RFC 5545 §3.1), CRLF-terminated.
fn fold(line: &str, out: &mut String) {
    let mut width = 0;
    for c in line.chars() {
        let n = c.len_utf8();
        if width + n > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += n;
    }
    out.push_str("\r\n");
}

/// Unix seconds → `YYYYMMDDTHHMMSSZ`.
pub fn ics_utc(ts: i64) -> String {
    let days = ts.div_euclid(86_400);
    let secs = ts.rem_euclid(86_400);
    // Civil-from-days (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

/// `METHOD:REPLY` calendar object answering `inv` as `attendee`.
pub fn build_reply(
    inv: &Invite,
    attendee_email: &str,
    attendee_name: &str,
    answer: PartStat,
    now: i64,
) -> String {
    let mut out = String::new();
    let mut put = |l: &str| fold(l, &mut out);
    put("BEGIN:VCALENDAR");
    put("PRODID:-//email-server//RSVP//EN");
    put("VERSION:2.0");
    put("METHOD:REPLY");
    for tz in &inv.raw_timezones {
        for l in tz.split("\r\n") {
            put(l);
        }
    }
    put("BEGIN:VEVENT");
    put(&format!("UID:{}", inv.uid));
    put(&format!("SEQUENCE:{}", inv.sequence));
    put(&format!("DTSTAMP:{}", ics_utc(now)));
    for raw in [&inv.raw_recurrence_id, &inv.raw_dtstart, &inv.raw_dtend]
        .into_iter()
        .flatten()
    {
        put(raw);
    }
    if let Some(o) = &inv.raw_organizer {
        put(o);
    }
    let cn = attendee_name.replace('"', "");
    let cn = if cn.is_empty() {
        String::new()
    } else {
        format!(";CN=\"{cn}\"")
    };
    put(&format!(
        "ATTENDEE;PARTSTAT={}{cn}:mailto:{}",
        answer.ics(),
        attendee_email
    ));
    put(&format!("SUMMARY:{}", escape(&inv.summary)));
    put("END:VEVENT");
    put("END:VCALENDAR");
    out
}

/// The attendee entry that is one of the user's addresses.
pub fn own_attendee<'a>(cfg: &Config, inv: &'a Invite) -> Option<&'a Attendee> {
    inv.attendees.iter().find(|a| cfg.is_own_address(&a.email))
}

/// Reply email (to the organizer) carrying the `METHOD:REPLY` object.
pub fn rsvp_email(
    inv: &Invite,
    from_email: &str,
    from_name: &str,
    attendee_email: &str,
    answer: PartStat,
    parent: Option<&MessageRow>,
    now: i64,
) -> Option<OutgoingEmail> {
    if !inv.is_request() {
        return None;
    }
    let organizer = inv.organizer.clone()?;
    let ics = build_reply(inv, attendee_email, from_name, answer, now);
    let who = if from_name.is_empty() {
        attendee_email
    } else {
        from_name
    };
    let title = if inv.summary.is_empty() {
        "(no title)"
    } else {
        inv.summary.as_str()
    };
    let verb = match answer {
        PartStat::Accepted => "accepted",
        PartStat::Tentative => "tentatively accepted",
        PartStat::Declined => "declined",
    };
    let (in_reply_to, references) = match parent {
        Some(m) => {
            crate::sender::reply_headers(&m.message_id_header, m.references_header.as_deref())
        }
        None => (None, Vec::new()),
    };
    Some(OutgoingEmail {
        from: from_email.to_string(),
        from_name: from_name.to_string(),
        to: vec![organizer],
        subject: format!("{}: {title}", answer.label()).replace(['\r', '\n'], " "),
        text: format!("{who} has {verb} this invitation: {title}"),
        message_id: generate_message_id(from_email),
        in_reply_to,
        references,
        attachments: vec![Attachment {
            filename: "reply.ics".into(),
            content_type: "text/calendar; method=REPLY; charset=UTF-8".into(),
            data: ics.into_bytes(),
        }],
        ..Default::default()
    })
}

// --- storage -------------------------------------------------------------

/// Store (or replace) the invite text of a message.
pub fn store(conn: &Connection, gm_msgid: i64, ics: &str) -> DbResult<()> {
    conn.execute(
        "INSERT INTO message_ics (gm_msgid, ics) VALUES (?1, ?2)
         ON CONFLICT(gm_msgid) DO UPDATE SET ics = excluded.ics",
        params![gm_msgid, ics],
    )?;
    Ok(())
}

/// Stored invite of one message: (gm_thrid, ics, rsvp).
pub fn get(conn: &Connection, gm_msgid: i64) -> DbResult<Option<(i64, String, Option<String>)>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT m.gm_thrid, i.ics, {RSVP_COL} FROM message_ics i
                 JOIN messages m ON m.gm_msgid = i.gm_msgid WHERE i.gm_msgid = ?1"
            ),
            [gm_msgid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?)
}

/// Invites of a thread, oldest first: (gm_msgid, ics, rsvp).
pub fn for_thread(
    conn: &Connection,
    gm_thrid: i64,
) -> DbResult<Vec<(i64, String, Option<String>)>> {
    let mut st = conn.prepare(&format!(
        "SELECT i.gm_msgid, i.ics, {RSVP_COL} FROM message_ics i
         JOIN messages m ON m.gm_msgid = i.gm_msgid
         WHERE m.gm_thrid = ?1 ORDER BY m.received_at ASC"
    ))?;
    let rows = st
        .query_map([gm_thrid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Record an answer queued as outbox row `outbox_id` (undoing the send voids it).
pub fn set_rsvp(
    conn: &Connection,
    gm_msgid: i64,
    answer: PartStat,
    outbox_id: &str,
) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE message_ics SET rsvp = ?2, rsvp_at = ?3, rsvp_outbox_id = ?4 WHERE gm_msgid = ?1",
        params![gm_msgid, answer.as_str(), now_unix(), outbox_id],
    )? > 0)
}

/// Record an answer that went to Google Calendar directly (no outbox row to undo).
pub fn set_rsvp_local(conn: &Connection, gm_msgid: i64, answer: PartStat) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE message_ics SET rsvp = ?2, rsvp_at = ?3, rsvp_outbox_id = NULL WHERE gm_msgid = ?1",
        params![gm_msgid, answer.as_str(), now_unix()],
    )? > 0)
}

/// (gm_thrid, gm_msgid, ics, rsvp) of a thread's newest message.
pub type NewestInvite = (i64, i64, String, Option<String>);

/// The invite of each thread whose NEWEST message carries one, in one query:
/// (gm_thrid, gm_msgid, ics, rsvp).
pub fn newest_for_threads(conn: &Connection, thrids: &[i64]) -> DbResult<Vec<NewestInvite>> {
    let mut out = Vec::new();
    for chunk in thrids.chunks(400) {
        let ids = chunk
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let mut st = conn.prepare(&format!(
            "SELECT m.gm_thrid, i.gm_msgid, i.ics, {RSVP_COL} FROM messages m
             JOIN message_ics i ON i.gm_msgid = m.gm_msgid
             WHERE m.gm_thrid IN ({ids}) AND m.id = (
                 SELECT m2.id FROM messages m2 WHERE m2.gm_thrid = m.gm_thrid
                 ORDER BY m2.received_at DESC, m2.id DESC LIMIT 1)"
        ))?;
        let rows = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        out.extend(rows);
    }
    Ok(out)
}

/// `rsvp` unless its outbox row was cancelled (Undo Send deletes it).
const RSVP_COL: &str = "CASE WHEN i.rsvp_outbox_id IS NULL
    OR EXISTS (SELECT 1 FROM outbox o WHERE o.id = i.rsvp_outbox_id) THEN i.rsvp END";

#[cfg(test)]
mod tests {
    use super::*;

    const REQ: &str = "BEGIN:VCALENDAR\r\nPRODID:-//Google Inc//Google Calendar 70.9054//EN\r\n\
VERSION:2.0\r\nMETHOD:REQUEST\r\nBEGIN:VTIMEZONE\r\nTZID:Europe/Prague\r\nBEGIN:STANDARD\r\n\
TZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nDTSTART:19701025T030000\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nDTSTART;TZID=Europe/Prague:20261215T100000\r\nDTEND;TZID=Europe/Prague:20261215T110000\r\n\
DTSTAMP:20261201T090000Z\r\nORGANIZER;CN=Boss Person:mailto:boss@co.com\r\nUID:abc123@google.com\r\n\
ATTENDEE;CUTYPE=INDIVIDUAL;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE;CN=\"Me: Myself\";X-NUM-GUESTS=0:mailto:You@Domain-A.com\r\n\
ATTENDEE;PARTSTAT=ACCEPTED;CN=Boss Person:mailto:boss@co.com\r\nSEQUENCE:2\r\n\
SUMMARY:Quarterly review\\, Q4\r\nBEGIN:VALARM\r\nACTION:EMAIL\r\n\
DESCRIPTION:This is an event reminder\r\nATTENDEE:mailto:alarm@x.com\r\nEND:VALARM\r\nLOCATION:Room 1\r\nDESCRIPTION:Line one\\nline two that is long enough to be\r\n  folded by the sender\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn parses_request() {
        let inv = parse(REQ).unwrap();
        assert_eq!(inv.method, "REQUEST");
        assert!(inv.is_request());
        assert_eq!(inv.uid, "abc123@google.com");
        assert_eq!(inv.summary, "Quarterly review, Q4");
        assert_eq!(inv.location, "Room 1");
        assert_eq!(
            inv.description,
            "Line one\nline two that is long enough to be folded by the sender"
        );
        assert_eq!(inv.organizer.as_deref(), Some("boss@co.com"));
        assert_eq!(inv.organizer_name, "Boss Person");
        assert_eq!(inv.start, "2026-12-15 10:00 (Europe/Prague)");
        assert_eq!(inv.end, "2026-12-15 11:00 (Europe/Prague)");
        assert_eq!(inv.sequence, 2);
        assert_eq!(inv.attendees.len(), 2);
        assert_eq!(inv.attendees[0].email, "you@domain-a.com");
        assert_eq!(inv.attendees[0].name, "Me: Myself");
        assert_eq!(inv.attendees[0].partstat, "NEEDS-ACTION");
        assert_eq!(inv.raw_timezones.len(), 1);
    }

    #[test]
    fn non_ascii_time_does_not_panic() {
        let inv =
            parse("BEGIN:VEVENT\nUID:x\nDTSTART:20261215T\u{e9}\u{e9}\nEND:VEVENT\n").unwrap();
        assert_eq!(inv.start, "2026-12-15");
    }

    #[test]
    fn no_event_is_none_and_utc_and_date_times() {
        assert!(parse("BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n").is_none());
        let t = "BEGIN:VEVENT\nUID:x\nDTSTART:20261215T100000Z\nDTEND;VALUE=DATE:20261216\nEND:VEVENT\n";
        let inv = parse(t).unwrap();
        assert_eq!(inv.start, "2026-12-15 10:00 UTC");
        assert_eq!(inv.end, "2026-12-16");
        assert_eq!(inv.method, "PUBLISH");
        assert!(!inv.is_request());
    }

    #[test]
    fn utc_stamp() {
        assert_eq!(ics_utc(0), "19700101T000000Z");
        assert_eq!(ics_utc(1_796_083_200), "20261201T000000Z");
        assert_eq!(ics_utc(951_825_600), "20000229T120000Z");
    }

    #[test]
    fn reply_echoes_event_and_sets_partstat() {
        let inv = parse(REQ).unwrap();
        let r = build_reply(
            &inv,
            "you@domain-a.com",
            "Your Name",
            PartStat::Tentative,
            0,
        );
        assert!(r.contains("METHOD:REPLY\r\n"), "{r}");
        assert!(r.contains("UID:abc123@google.com\r\n"));
        assert!(r.contains("SEQUENCE:2\r\n"));
        assert!(r.contains("DTSTAMP:19700101T000000Z\r\n"));
        assert!(r.contains("DTSTART;TZID=Europe/Prague:20261215T100000\r\n"));
        assert!(r.contains("ORGANIZER;CN=Boss Person:mailto:boss@co.com\r\n"));
        assert!(
            r.contains("ATTENDEE;PARTSTAT=TENTATIVE;CN=\"Your Name\":mailto:you@domain-a.com\r\n")
        );
        assert!(r.contains("SUMMARY:Quarterly review\\, Q4\r\n"));
        assert!(r.contains("BEGIN:VTIMEZONE\r\nTZID:Europe/Prague\r\n"));
        assert!(r.lines().all(|l| l.len() <= 76), "{r}");
        assert!(r.ends_with("END:VCALENDAR\r\n"));
        // Only one ATTENDEE (ours) in a reply.
        assert_eq!(r.matches("ATTENDEE").count(), 1);
    }

    #[test]
    fn long_lines_fold() {
        let mut out = String::new();
        fold(&"x".repeat(200), &mut out);
        let lines: Vec<&str> = out.split("\r\n").collect();
        assert_eq!(lines[0].len(), 75);
        assert!(lines[1].starts_with(' '));
        assert_eq!(unfold(&out)[0], "x".repeat(200));
    }

    #[test]
    fn rsvp_email_goes_to_organizer_with_calendar_part() {
        let inv = parse(REQ).unwrap();
        let e = rsvp_email(
            &inv,
            "you@domain-a.com",
            "Your Name",
            "you@domain-a.com",
            PartStat::Accepted,
            None,
            0,
        )
        .unwrap();
        assert_eq!(e.to, vec!["boss@co.com".to_string()]);
        assert_eq!(e.subject, "Accepted: Quarterly review, Q4");
        let mut evil = inv.clone();
        evil.summary = "Hi\r\nBcc: x@evil.example".into();
        let e2 = rsvp_email(
            &evil,
            "you@domain-a.com",
            "Your Name",
            "you@domain-a.com",
            PartStat::Accepted,
            None,
            0,
        )
        .unwrap();
        assert!(!e2.subject.contains(['\r', '\n']), "{:?}", e2.subject);
        assert_eq!(e.attachments.len(), 1);
        let mime = String::from_utf8(crate::sender::build_mime(&e)).unwrap();
        assert!(mime.contains("text/calendar"), "{mime}");
        assert!(mime.to_ascii_lowercase().contains("method=reply"), "{mime}");
        let cancel = Invite {
            method: "CANCEL".into(),
            ..inv
        };
        assert!(rsvp_email(&cancel, "a@b.c", "", "a@b.c", PartStat::Accepted, None, 0).is_none());
    }

    #[test]
    fn partstat_parse() {
        assert_eq!(PartStat::parse("Accept"), Some(PartStat::Accepted));
        assert_eq!(PartStat::parse("tentative"), Some(PartStat::Tentative));
        assert_eq!(PartStat::parse("declined"), Some(PartStat::Declined));
        assert_eq!(PartStat::parse("x"), None);
    }

    #[test]
    fn storage_roundtrip() {
        use crate::db::threads::{NewMessage, upsert_message};
        let db = crate::db::Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let m = NewMessage {
                gm_msgid: 7,
                gm_thrid: 70,
                message_id_header: "<m@x>".into(),
                from_addr: "boss@co.com".into(),
                subject: "Invite".into(),
                has_ics: true,
                received_at: 1,
                ..Default::default()
            };
            upsert_message(c, &m, crate::db::Container::Screener)?;
            store(c, 7, REQ)?;
            store(c, 7, REQ)?;
            assert_eq!(for_thread(c, 70)?.len(), 1);
            let ob = crate::db::outbox::enqueue(c, "me@a.com", "{}", i64::MAX)?;
            assert!(set_rsvp(c, 7, PartStat::Declined, &ob)?);
            let (thr, ics, rsvp) = get(c, 7)?.unwrap();
            assert_eq!((thr, rsvp.as_deref()), (70, Some("declined")));
            // Undo Send voids the answer.
            assert!(crate::db::outbox::cancel(c, &ob, 0)?);
            assert_eq!(get(c, 7)?.unwrap().2, None);
            assert_eq!(for_thread(c, 70)?[0].2, None);
            assert!(ics.contains("VEVENT"));
            assert!(get(c, 8)?.is_none());
            Ok(())
        })
        .unwrap();
    }
}
