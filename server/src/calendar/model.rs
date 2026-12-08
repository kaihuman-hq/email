//! Calendar `Event` / `EventInput` (the JSON contract in `docs/workflow-api.md`, "Calendar")
//! and the conversion from / to Google Calendar API v3 resources. Pure: no I/O.

use std::sync::OnceLock;

use regex::Regex;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::days_from_civil;
use crate::push::b64url_encode;

pub const MAX_SUMMARY: usize = 1024;
pub const MAX_DESCRIPTION: usize = 8 * 1024;
pub const MAX_ATTENDEES: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attendee {
    pub email: String,
    pub name: String,
    pub status: String,
    pub optional: bool,
    pub me: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub etag: String,
    pub recurring_id: Option<String>,
    pub ical_uid: String,
    pub all_day: bool,
    pub start_ts: i64,
    pub end_ts: i64,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub tz: String,
    pub status: String,
    pub summary: String,
    pub location: String,
    pub description: String,
    pub html_link: String,
    pub meet_link: String,
    pub organizer: String,
    pub is_organizer: bool,
    pub my_status: String,
    pub attendees: Vec<Attendee>,
    pub rrule: Vec<String>,
    pub color: String,
}

/// Start or end of an input: wall time + IANA zone, or an all-day date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Time {
    Local { local: String, tz: String },
    Date { date: String },
}

/// Create / partial update body; absent = unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventInput {
    pub summary: Option<String>,
    pub start: Option<Time>,
    pub end: Option<Time>,
    pub location: Option<String>,
    pub description: Option<String>,
    pub attendees: Option<Vec<String>>,
    pub rrule: Option<Vec<String>>,
    pub meet: Option<bool>,
}

/// A validation failure with a short, fixed reason (safe to show).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid(pub &'static str);

fn re(cell: &'static OnceLock<Regex>, p: &str) -> &'static Regex {
    // The patterns are literals below.
    cell.get_or_init(|| Regex::new(p).expect("valid regex"))
}

/// `[A-Za-z0-9_]{1,1024}`: safe to put in a URL path.
pub fn valid_id(id: &str) -> bool {
    (1..=1024).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn valid_local(s: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    re(&R, r"^\d{4}-\d\d-\d\dT\d\d:\d\d(:\d\d)?$").is_match(s) && parse_local(s).is_some()
}

fn valid_tz(s: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    re(&R, r"^[A-Za-z_+\-/]{1,64}$").is_match(s)
}

fn valid_date(s: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    re(&R, r"^\d{4}-\d\d-\d\d$").is_match(s) && parse_date(s).is_some()
}

fn num(s: &str) -> Option<i64> {
    s.parse().ok()
}

/// `YYYY-MM-DD` -> days since the epoch (range-checked, month length not).
pub(crate) fn parse_date(s: &str) -> Option<i64> {
    let (y, m, d) = (num(s.get(0..4)?)?, num(s.get(5..7)?)?, num(s.get(8..10)?)?);
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| days_from_civil(y, m, d))
}

/// `YYYY-MM-DDTHH:MM[:SS]` -> seconds as if UTC (comparison only).
pub(crate) fn parse_local(s: &str) -> Option<i64> {
    let days = parse_date(s.get(0..10)?)?;
    let (h, mi) = (num(s.get(11..13)?)?, num(s.get(14..16)?)?);
    let sec = if s.len() > 16 {
        num(s.get(17..19)?)?
    } else {
        0
    };
    ((0..24).contains(&h) && (0..60).contains(&mi) && (0..60).contains(&sec))
        .then(|| days * 86400 + h * 3600 + mi * 60 + sec)
}

/// RFC 3339 with offset (`Z`, `+01:00`, optional fraction) -> UTC seconds.
fn parse_rfc3339(s: &str) -> Option<i64> {
    let local = parse_local(s.get(0..19)?)?;
    if s.as_bytes().get(10) != Some(&b'T') {
        return None;
    }
    let mut rest = &s[19..];
    if let Some(r) = rest.strip_prefix('.') {
        let n = r.bytes().take_while(u8::is_ascii_digit).count();
        rest = &r[n..];
    }
    let off = if rest == "Z" || rest == "z" {
        0
    } else {
        let sign = match rest.as_bytes().first()? {
            b'+' => 1,
            b'-' => -1,
            _ => return None,
        };
        if rest.len() != 6 || rest.as_bytes()[3] != b':' {
            return None;
        }
        sign * (num(&rest[1..3])? * 3600 + num(&rest[4..6])? * 60)
    };
    Some(local - off)
}

fn valid_address(a: &str) -> bool {
    let Some((l, d)) = a.split_once('@') else {
        return false;
    };
    a.len() <= 254
        && !l.is_empty()
        && l.len() <= 64
        && l.bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'<' | b'>' | b'@' | b'"' | b',' | b';'))
        && d.contains('.')
        && !d.starts_with('.')
        && !d.ends_with('.')
        && d.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

fn host_allowed(url: &str, hosts: &[&str]) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    !auth.contains('@') && hosts.contains(&auth.to_ascii_lowercase().as_str())
}

fn safe_link(url: &str, hosts: &[&str]) -> String {
    if host_allowed(url, hosts) {
        url.to_string()
    } else {
        String::new()
    }
}

const CAL_HOSTS: &[&str] = &["google.com", "www.google.com", "calendar.google.com"];
const MEET_HOSTS: &[&str] = &["meet.google.com"];

/// Google `colorId` -> hue (0-359) as a string; Graphite and unknown ids have none.
fn color_hue(id: &str) -> &'static str {
    match id {
        "1" => "225",
        "2" => "161",
        "3" => "275",
        "4" => "5",
        "5" => "46",
        "6" => "31",
        "7" => "182",
        "9" => "222",
        "10" => "116",
        "11" => "359",
        _ => "",
    }
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|&e| e <= 8);
        let rep = end.and_then(|e| match &rest[1..e] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            n => n
                .strip_prefix('#')
                .and_then(|d| match d.strip_prefix(['x', 'X']) {
                    Some(h) => u32::from_str_radix(h, 16).ok(),
                    None => d.parse().ok(),
                })
                .and_then(char::from_u32),
        });
        match (rep, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Google descriptions may hold HTML: drop tags, `<br>` / `</p>` / `</div>` / `</li>` become
/// newlines, entities are decoded. The result is text only.
pub fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let tag_start = c == '<'
            && matches!(it.peek(), Some((_, n)) if n.is_ascii_alphabetic() || *n == '/' || *n == '!');
        if !tag_start {
            out.push(c);
            continue;
        }
        let Some(len) = s[i..].find('>') else {
            break;
        };
        let name: String = s[i + 1..i + len]
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        let closing = s[i + 1..].starts_with('/');
        if name == "br" || (closing && matches!(name.as_str(), "p" | "div" | "li")) {
            out.push('\n');
        }
        while it.peek().is_some_and(|(j, _)| *j <= i + len) {
            it.next();
        }
    }
    decode_entities(&out).trim().to_string()
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

/// One endpoint of a Google event: (ts, date, tz).
fn endpoint(v: &Value) -> Option<(i64, Option<String>, String)> {
    let tz = text(v, "timeZone");
    if let Some(dt) = v.get("dateTime").and_then(Value::as_str) {
        return Some((parse_rfc3339(dt)?, None, tz));
    }
    let d = v.get("date")?.as_str()?;
    if !valid_date(d) {
        return None;
    }
    Some((parse_date(d)? * 86400, Some(d.to_string()), tz))
}

/// A Google `events` resource -> [`Event`]; `None` when it has no usable id or start.
pub fn from_google(v: &Value) -> Option<Event> {
    let id = v.get("id")?.as_str().filter(|i| valid_id(i))?.to_string();
    let (start_ts, start_date, tz) = endpoint(v.get("start")?)?;
    let all_day = start_date.is_some();
    let (end_ts, end_date, _) = match v.get("end").and_then(endpoint) {
        Some(e) if e.1.is_some() == all_day => e,
        _ if all_day => (start_ts + 86400, start_date.clone(), String::new()),
        _ => (start_ts, None, String::new()),
    };
    let status = v
        .get("status")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "tentative" | "cancelled"))
        .unwrap_or("confirmed");
    let org = v.get("organizer");
    let me = v
        .get("attendees")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let attendees: Vec<Attendee> = me
        .iter()
        .filter_map(|a| {
            Some(Attendee {
                email: a.get("email")?.as_str()?.to_string(),
                name: text(a, "displayName"),
                status: a
                    .get("responseStatus")
                    .and_then(Value::as_str)
                    .unwrap_or("needsAction")
                    .to_string(),
                optional: a.get("optional").and_then(Value::as_bool).unwrap_or(false),
                me: a.get("self").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .take(MAX_ATTENDEES)
        .collect();
    let meet = v
        .get("hangoutLink")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            v.pointer("/conferenceData/entryPoints")?
                .as_array()?
                .iter()
                .find(|e| e.get("entryPointType").and_then(Value::as_str) == Some("video"))
                .and_then(|e| e.get("uri")?.as_str().map(str::to_string))
        })
        .unwrap_or_default();
    Some(Event {
        id,
        etag: text(v, "etag"),
        recurring_id: v
            .get("recurringEventId")
            .and_then(Value::as_str)
            .map(str::to_string),
        ical_uid: text(v, "iCalUID"),
        all_day,
        start_ts,
        end_ts,
        start_date,
        end_date,
        tz,
        status: status.into(),
        summary: text(v, "summary"),
        location: text(v, "location"),
        description: strip_html(&text(v, "description")),
        html_link: safe_link(&text(v, "htmlLink"), CAL_HOSTS),
        meet_link: safe_link(&meet, MEET_HOSTS),
        organizer: org.map(|o| text(o, "email")).unwrap_or_default(),
        is_organizer: org.is_none_or(|o| o.get("self").and_then(Value::as_bool) == Some(true)),
        my_status: attendees
            .iter()
            .find(|a| a.me)
            .map(|a| a.status.clone())
            .unwrap_or_default(),
        attendees,
        rrule: Vec::new(),
        color: color_hue(v.get("colorId").and_then(Value::as_str).unwrap_or("")).into(),
    })
}

/// Validated, normalised `(kind, ordering key)` of a time, and its Google JSON.
fn time_json(t: &Time) -> Result<(Value, i64, Option<&str>), Invalid> {
    match t {
        Time::Local { local, tz } => {
            if !valid_local(local) {
                return Err(Invalid("bad local time"));
            }
            if !valid_tz(tz) {
                return Err(Invalid("bad time zone"));
            }
            let full = if local.len() == 16 {
                format!("{local}:00")
            } else {
                local.clone()
            };
            let key = parse_local(local).ok_or(Invalid("bad local time"))?;
            Ok((json!({"dateTime": full, "timeZone": tz}), key, Some(tz)))
        }
        Time::Date { date } => {
            if !valid_date(date) {
                return Err(Invalid("bad date"));
            }
            let key = parse_date(date).ok_or(Invalid("bad date"))?;
            Ok((json!({"date": date}), key, None))
        }
    }
}

/// Google JSON of a validated [`Time`].
pub(crate) fn time_value(t: &Time) -> Result<Value, Invalid> {
    time_json(t).map(|x| x.0)
}

fn rrule_ok(l: &str) -> bool {
    l.len() <= 512
        && !l.chars().any(char::is_control)
        && ["RRULE:", "EXRULE:", "RDATE", "EXDATE"]
            .iter()
            .any(|p| l.starts_with(p))
}

/// Google request body for an insert / patch. Only fields that are set are sent. When `meet`
/// is true the caller must pass `conferenceDataVersion=1`.
pub fn to_google(i: &EventInput) -> Result<Value, Invalid> {
    let mut o = serde_json::Map::new();
    if let Some(s) = &i.summary {
        if s.len() > MAX_SUMMARY {
            return Err(Invalid("summary too long"));
        }
        o.insert("summary".into(), json!(s));
    }
    if let Some(s) = &i.location {
        if s.len() > MAX_SUMMARY {
            return Err(Invalid("location too long"));
        }
        o.insert("location".into(), json!(s));
    }
    if let Some(s) = &i.description {
        if s.len() > MAX_DESCRIPTION {
            return Err(Invalid("description too long"));
        }
        o.insert("description".into(), json!(s));
    }
    let st = i.start.as_ref().map(time_json).transpose()?;
    let en = i.end.as_ref().map(time_json).transpose()?;
    if let (Some(a), Some(b)) = (&i.start, &i.end) {
        if matches!(a, Time::Date { .. }) != matches!(b, Time::Date { .. }) {
            return Err(Invalid("start and end differ in kind"));
        }
        let (Some((_, ka, za)), Some((_, kb, zb))) = (&st, &en) else {
            unreachable!("both validated above");
        };
        if za == zb && kb <= ka {
            return Err(Invalid("end must be after start"));
        }
    }
    if let Some((v, ..)) = st {
        o.insert("start".into(), v);
    }
    if let Some((v, ..)) = en {
        o.insert("end".into(), v);
    }
    if let Some(list) = &i.attendees {
        if list.len() > MAX_ATTENDEES || !list.iter().all(|a| valid_address(a)) {
            return Err(Invalid("bad attendees"));
        }
        let a: Vec<Value> = list.iter().map(|e| json!({"email": e})).collect();
        o.insert("attendees".into(), Value::Array(a));
    }
    if let Some(r) = &i.rrule {
        if r.len() > 10 || !r.iter().all(|l| rrule_ok(l)) {
            return Err(Invalid("bad recurrence"));
        }
        o.insert("recurrence".into(), json!(r));
    }
    if i.meet == Some(true) {
        let mut b = [0u8; 16];
        SystemRandom::new()
            .fill(&mut b)
            .expect("system randomness unavailable");
        o.insert(
            "conferenceData".into(),
            json!({"createRequest": {
                "requestId": b64url_encode(&b),
                "conferenceSolutionKey": {"type": "hangoutsMeet"}
            }}),
        );
    }
    Ok(Value::Object(o))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timed() -> Value {
        json!({
            "id": "abc123", "etag": "\"e1\"", "status": "confirmed", "summary": "Standup",
            "iCalUID": "abc123@google.com",
            "htmlLink": "https://www.google.com/calendar/event?eid=abc",
            "hangoutLink": "https://meet.google.com/aaa-bbbb-ccc",
            "start": {"dateTime": "2026-12-15T10:00:00+01:00", "timeZone": "Europe/Berlin"},
            "end": {"dateTime": "2026-12-15T10:30:00+01:00"},
            "organizer": {"email": "boss@example.com"},
            "attendees": [
              {"email": "boss@example.com", "organizer": true, "responseStatus": "accepted"},
              {"email": "me@example.com", "self": true, "responseStatus": "tentative", "optional": true},
              {"email": "x@example.com", "displayName": "X"}
            ],
            "colorId": "11"
        })
    }

    #[test]
    fn parses_timed() {
        let e = from_google(&timed()).unwrap();
        assert_eq!(e.start_ts, 1_797_325_200); // 2026-12-15T09:00:00Z
        assert_eq!(e.end_ts, e.start_ts + 1800);
        assert!(!e.all_day && e.start_date.is_none() && e.rrule.is_empty());
        assert_eq!(e.tz, "Europe/Berlin");
        assert_eq!(e.my_status, "tentative");
        assert!(!e.is_organizer);
        assert_eq!(e.organizer, "boss@example.com");
        assert_eq!(e.attendees.len(), 3);
        assert!(e.attendees[1].me && e.attendees[1].optional);
        assert_eq!(e.attendees[2].status, "needsAction");
        assert_eq!(e.attendees[2].name, "X");
        assert_eq!(e.meet_link, "https://meet.google.com/aaa-bbbb-ccc");
        assert!(e.html_link.starts_with("https://www.google.com/"));
        assert_eq!(e.color, "359");
        assert_eq!(e.recurring_id, None);
        let j = serde_json::to_value(&e).unwrap();
        assert!(j["recurring_id"].is_null());
        assert_eq!(j["rrule"], json!([]));
    }

    #[test]
    fn organizer_self_and_missing() {
        let mut v = timed();
        v["organizer"] = json!({"email": "me@example.com", "self": true});
        assert!(from_google(&v).unwrap().is_organizer);
        v.as_object_mut().unwrap().remove("organizer");
        assert!(from_google(&v).unwrap().is_organizer);
    }

    #[test]
    fn parses_all_day_and_multi_day() {
        let v = json!({"id": "d1", "summary": "Trip",
            "start": {"date": "2026-12-24"}, "end": {"date": "2026-12-27"}});
        let e = from_google(&v).unwrap();
        assert!(e.all_day);
        assert_eq!(e.start_date.as_deref(), Some("2026-12-24"));
        assert_eq!(e.end_date.as_deref(), Some("2026-12-27"));
        assert_eq!(e.start_ts % 86400, 0);
        assert_eq!(e.end_ts - e.start_ts, 3 * 86400);
        // Timed, over midnight.
        let v = json!({"id": "n1", "start": {"dateTime": "2026-12-24T22:00:00Z"},
            "end": {"dateTime": "2026-12-25T02:00:00Z"}});
        let e = from_google(&v).unwrap();
        assert_eq!(e.end_ts - e.start_ts, 4 * 3600);
    }

    #[test]
    fn keeps_cancelled_and_instance_ids() {
        let v = json!({"id": "m_20261215T090000Z", "status": "cancelled",
            "recurringEventId": "m", "start": {"dateTime": "2026-12-15T09:00:00Z"},
            "end": {"dateTime": "2026-12-15T10:00:00Z"}});
        let e = from_google(&v).unwrap();
        assert_eq!(e.status, "cancelled");
        assert_eq!(e.recurring_id.as_deref(), Some("m"));
    }

    #[test]
    fn rejects_bad_google_events() {
        assert!(from_google(&json!({"id": "a/b", "start": {"date": "2026-12-01"}})).is_none());
        assert!(from_google(&json!({"id": "a"})).is_none());
        assert!(from_google(&json!({"id": "a", "start": {"dateTime": "nope"}})).is_none());
    }

    #[test]
    fn links_only_on_google_hosts() {
        let mut v = timed();
        v["htmlLink"] = json!("https://google.com.evil.example/x");
        v["hangoutLink"] = json!("http://meet.google.com/x");
        let e = from_google(&v).unwrap();
        assert_eq!((e.html_link.as_str(), e.meet_link.as_str()), ("", ""));
        v["htmlLink"] = json!("https://evil.example/https://google.com/");
        v["hangoutLink"] = json!("https://meet.google.com@evil.example/x");
        let e = from_google(&v).unwrap();
        assert_eq!((e.html_link.as_str(), e.meet_link.as_str()), ("", ""));
    }

    #[test]
    fn strips_html_description() {
        let mut v = timed();
        v["description"] = json!(
            "<p>Hello <b>team</b> &amp; friends</p><a href=\"https://x\">link</a><br>Next &lt;b&gt; &#65;<script>x</script>"
        );
        let d = from_google(&v).unwrap().description;
        assert_eq!(d, "Hello team & friends\nlink\nNext <b> Ax");
        assert_eq!(strip_html("a < b and c > d"), "a < b and c > d");
        assert_eq!(strip_html("one<br/>two"), "one\ntwo");
    }

    fn local(l: &str, tz: &str) -> Time {
        Time::Local {
            local: l.into(),
            tz: tz.into(),
        }
    }

    #[test]
    fn builds_google_body() {
        let i = EventInput {
            summary: Some("Lunch".into()),
            start: Some(local("2026-12-15T12:00", "Europe/Berlin")),
            end: Some(local("2026-12-15T13:00:30", "Europe/Berlin")),
            attendees: Some(vec!["a@example.com".into()]),
            rrule: Some(vec!["RRULE:FREQ=WEEKLY;BYDAY=TU".into()]),
            meet: Some(true),
            ..Default::default()
        };
        let g = to_google(&i).unwrap();
        assert_eq!(g["start"]["dateTime"], "2026-12-15T12:00:00");
        assert_eq!(g["start"]["timeZone"], "Europe/Berlin");
        assert_eq!(g["end"]["dateTime"], "2026-12-15T13:00:30");
        assert_eq!(g["attendees"][0]["email"], "a@example.com");
        assert_eq!(g["recurrence"][0], "RRULE:FREQ=WEEKLY;BYDAY=TU");
        assert!(
            g["conferenceData"]["createRequest"]["requestId"]
                .as_str()
                .unwrap()
                .len()
                >= 16
        );
        // Partial: only what is set.
        let p = to_google(&EventInput {
            location: Some("Room".into()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(p, json!({"location": "Room"}));
        let d = to_google(&EventInput {
            start: Some(Time::Date {
                date: "2026-12-24".into(),
            }),
            end: Some(Time::Date {
                date: "2026-12-25".into(),
            }),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(d["end"], json!({"date": "2026-12-25"}));
    }

    #[test]
    fn input_json_shapes() {
        let i: EventInput = serde_json::from_value(json!({
            "summary": "x", "start": {"local": "2026-12-15T10:00", "tz": "UTC"},
            "end": {"date": "2026-12-16"}}))
        .unwrap();
        assert!(matches!(i.start, Some(Time::Local { .. })));
        assert!(matches!(i.end, Some(Time::Date { .. })));
        assert_eq!(to_google(&i), Err(Invalid("start and end differ in kind")));
    }

    #[test]
    fn rejects_invalid_input() {
        let bad = |i: EventInput| to_google(&i).is_err();
        let st = |l: &str, tz: &str| EventInput {
            start: Some(local(l, tz)),
            ..Default::default()
        };
        assert!(bad(st("2026-12-15T10:00", "Europe/Berlin; rm")));
        assert!(bad(st("2026-12-15T10:00", "")));
        assert!(bad(st("2026-12-15 10:00", "UTC")));
        assert!(bad(st("2026-12-15T25:00", "UTC")));
        assert!(bad(st("2026-12-15T10:00+01:00", "UTC")));
        assert!(!bad(st("2026-12-15T10:00", "UTC")));
        assert!(bad(EventInput {
            start: Some(Time::Date {
                date: "2026-13-01".into()
            }),
            ..Default::default()
        }));
        assert!(bad(EventInput {
            start: Some(local("2026-12-15T10:00", "UTC")),
            end: Some(local("2026-12-15T10:00", "UTC")),
            ..Default::default()
        }));
        assert!(bad(EventInput {
            summary: Some("x".repeat(1025)),
            ..Default::default()
        }));
        assert!(bad(EventInput {
            description: Some("x".repeat(8193)),
            ..Default::default()
        }));
        assert!(bad(EventInput {
            attendees: Some(vec!["not an address".into()]),
            ..Default::default()
        }));
        assert!(bad(EventInput {
            attendees: Some(vec!["a@example.com".to_string(); 101]),
            ..Default::default()
        }));
        assert!(bad(EventInput {
            rrule: Some(vec!["FREQ=DAILY".into()]),
            ..Default::default()
        }));
    }

    #[test]
    fn ids() {
        assert!(valid_id("abc_123XYZ"));
        assert!(!valid_id(""));
        assert!(!valid_id("a/b"));
        assert!(!valid_id("a b"));
        assert!(!valid_id("../x"));
        assert!(!valid_id(&"a".repeat(1025)));
        assert!(valid_id(&"a".repeat(1024)));
    }
}
