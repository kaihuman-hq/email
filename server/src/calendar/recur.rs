//! Recurring events: pure planning of the Google calls for scope this / following / all
//! (`docs/plans/v18-r2.md` D4). The caller runs `ops` in order; when a later op fails it runs
//! `rollback`. No I/O, no time-zone database: wall times are shifted as plain numbers.

use serde_json::{Value, json};

use super::civil_from_days;
use super::model::{
    Event, EventInput, Invalid, Time, parse_date, parse_local, time_value, to_google,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    This,
    Following,
    All,
}

impl Scope {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "this" => Some(Self::This),
            "following" => Some(Self::Following),
            "all" => Some(Self::All),
            _ => None,
        }
    }
}

/// One Google call.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Patch { id: String, body: Value },
    Insert { body: Value },
    Delete { id: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub ops: Vec<Op>,
    /// Run when an op after the first fails (restores the master's old `recurrence`).
    pub rollback: Option<Op>,
}

/// The series master as Google returned it.
#[derive(Debug, Clone, PartialEq)]
pub struct Master {
    pub id: String,
    pub rrule: Vec<String>,
    pub start: Time,
    pub end: Time,
}

/// Wall start / end of a Google resource (`dateTime` first 19 chars + `timeZone`, or dates).
/// `None` when a timed endpoint has no `timeZone`.
pub fn wall_of(v: &Value) -> Option<(Time, Time)> {
    let one = |k: &str| -> Option<Time> {
        let e = v.get(k)?;
        if let Some(dt) = e.get("dateTime").and_then(Value::as_str) {
            let tz = e.get("timeZone")?.as_str()?;
            return Some(Time::Local {
                local: dt.get(0..19)?.to_string(),
                tz: tz.to_string(),
            });
        }
        Some(Time::Date {
            date: e.get("date")?.as_str()?.to_string(),
        })
    };
    Some((one("start")?, one("end")?))
}

/// Seconds for ordering / shifting (local wall as if UTC; dates at 00:00).
fn key(t: &Time) -> Option<i64> {
    match t {
        Time::Local { local, .. } => parse_local(local),
        Time::Date { date } => parse_date(date).map(|d| d * 86400),
    }
}

fn fmt_date(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn shift(t: &Time, delta: i64, tz: &str) -> Result<Time, Invalid> {
    let k = key(t).ok_or(Invalid("bad time"))? + delta;
    Ok(match t {
        Time::Local { .. } => {
            let (days, rem) = (k.div_euclid(86400), k.rem_euclid(86400));
            Time::Local {
                local: format!(
                    "{}T{:02}:{:02}:{:02}",
                    fmt_date(days),
                    rem / 3600,
                    rem % 3600 / 60,
                    rem % 60
                ),
                tz: tz.to_string(),
            }
        }
        Time::Date { .. } => Time::Date {
            date: fmt_date(k.div_euclid(86400)),
        },
    })
}

fn tz_of<'a>(t: &'a Time, fallback: &'a Time) -> &'a str {
    match (t, fallback) {
        (Time::Local { tz, .. }, _) | (_, Time::Local { tz, .. }) => tz,
        _ => "",
    }
}

/// `YYYYMMDDTHHMMSSZ` for a UTC instant.
fn utc_compact(ts: i64) -> String {
    let (days, rem) = (ts.div_euclid(86400), ts.rem_euclid(86400));
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// `UNTIL` for cutting a series before `inst`: its start minus 1 s in UTC form; all-day series
/// use the previous date (`YYYYMMDD`), which Google requires for DATE starts.
pub fn until_before(inst: &Event) -> String {
    match (&inst.start_date, inst.all_day) {
        (Some(_), true) => utc_compact(inst.start_ts - 86400)[..8].to_string(),
        _ => utc_compact(inst.start_ts - 1),
    }
}

/// The recurrence lines with `UNTIL` / `COUNT` of every RRULE replaced by `until`.
pub fn cut_rrule(lines: &[String], until: &str) -> Vec<String> {
    lines
        .iter()
        .map(|l| {
            if !l.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("RRULE:")) {
                return l.clone();
            }
            let mut parts: Vec<&str> = l[6..]
                .split(';')
                .filter(|p| {
                    let u = p.to_ascii_uppercase();
                    !u.starts_with("UNTIL=") && !u.starts_with("COUNT=") && !p.is_empty()
                })
                .collect();
            let u = format!("UNTIL={until}");
            parts.push(&u);
            format!("RRULE:{}", parts.join(";"))
        })
        .collect()
}

fn need_master(m: Option<&Master>) -> Result<&Master, Invalid> {
    m.ok_or(Invalid("not a recurring event"))
}

fn is_first(inst_wall: &(Time, Time), m: &Master) -> bool {
    key(&inst_wall.0) == key(&m.start)
}

/// Start / end after the edit, relative to the instance's wall times.
fn new_times(wall: &(Time, Time), input: &EventInput) -> Result<(Time, Time), Invalid> {
    let ds = match &input.start {
        Some(s) => key(s).ok_or(Invalid("bad time"))? - key(&wall.0).ok_or(Invalid("bad time"))?,
        None => 0,
    };
    let start = input.start.clone().unwrap_or_else(|| wall.0.clone());
    let end = match (&input.end, &input.start) {
        (Some(e), _) => e.clone(),
        (None, Some(s)) => shift(&wall.1, ds, tz_of(s, &wall.1))?,
        (None, None) => wall.1.clone(),
    };
    Ok((start, end))
}

/// `all` with a time change: the same delta on the master's start / end.
fn master_times(
    wall: &(Time, Time),
    m: &Master,
    input: &EventInput,
) -> Result<(Option<Time>, Option<Time>), Invalid> {
    let delta = |new: &Time, old: &Time| -> Result<i64, Invalid> {
        Ok(key(new).ok_or(Invalid("bad time"))? - key(old).ok_or(Invalid("bad time"))?)
    };
    let ds = input
        .start
        .as_ref()
        .map(|s| delta(s, &wall.0))
        .transpose()?;
    let de = input.end.as_ref().map(|e| delta(e, &wall.1)).transpose()?;
    let start = match (&input.start, ds) {
        (Some(s), Some(d)) => Some(shift(&m.start, d, tz_of(s, &m.start))?),
        _ => None,
    };
    let end = match (&input.end, de, &input.start, ds) {
        (Some(e), Some(d), ..) => Some(shift(&m.end, d, tz_of(e, &m.end))?),
        (None, _, Some(s), Some(d)) => Some(shift(&m.end, d, tz_of(s, &m.end))?),
        _ => None,
    };
    Ok((start, end))
}

/// Calls for an edit of a recurring instance.
pub fn plan_update(
    scope: Scope,
    inst: &Event,
    wall: &(Time, Time),
    master: Option<&Master>,
    input: &EventInput,
) -> Result<Plan, Invalid> {
    let plan = |ops| Plan {
        ops,
        rollback: None,
    };
    match scope {
        Scope::This => Ok(plan(vec![Op::Patch {
            id: inst.id.clone(),
            body: to_google(input)?,
        }])),
        Scope::All => all_update(wall, need_master(master)?, input),
        Scope::Following => {
            let m = need_master(master)?;
            if is_first(wall, m) {
                return all_update(wall, m, input);
            }
            let (start, end) = new_times(wall, input)?;
            let mut full = input.clone();
            full.start = Some(start);
            full.end = Some(end);
            let overlay = to_google(&full)?;
            let mut body = json!({});
            let b = body.as_object_mut().expect("object");
            if !inst.summary.is_empty() {
                b.insert("summary".into(), json!(inst.summary));
            }
            if !inst.location.is_empty() {
                b.insert("location".into(), json!(inst.location));
            }
            if !inst.description.is_empty() {
                b.insert("description".into(), json!(inst.description));
            }
            if !inst.attendees.is_empty() {
                let a: Vec<Value> = inst
                    .attendees
                    .iter()
                    .map(|a| json!({"email": a.email}))
                    .collect();
                b.insert("attendees".into(), Value::Array(a));
            }
            b.insert("recurrence".into(), json!(m.rrule));
            if let Some(o) = overlay.as_object() {
                for (k, v) in o {
                    b.insert(k.clone(), v.clone());
                }
            }
            Ok(Plan {
                ops: vec![cut_op(inst, m), Op::Insert { body }],
                rollback: Some(restore_op(m)),
            })
        }
    }
}

fn all_update(wall: &(Time, Time), m: &Master, input: &EventInput) -> Result<Plan, Invalid> {
    let (start, end) = master_times(wall, m, input)?;
    let mut body = to_google(&EventInput {
        start: None,
        end: None,
        ..input.clone()
    })?;
    let o = body.as_object_mut().expect("object");
    if let Some(s) = &start {
        o.insert("start".into(), time_value(s)?);
    }
    if let Some(e) = &end {
        o.insert("end".into(), time_value(e)?);
    }
    Ok(Plan {
        ops: vec![Op::Patch {
            id: m.id.clone(),
            body,
        }],
        rollback: None,
    })
}

fn cut_op(inst: &Event, m: &Master) -> Op {
    Op::Patch {
        id: m.id.clone(),
        body: json!({"recurrence": cut_rrule(&m.rrule, &until_before(inst))}),
    }
}

fn restore_op(m: &Master) -> Op {
    Op::Patch {
        id: m.id.clone(),
        body: json!({"recurrence": m.rrule}),
    }
}

/// Calls for deleting a recurring instance.
pub fn plan_delete(
    scope: Scope,
    inst: &Event,
    wall: &(Time, Time),
    master: Option<&Master>,
) -> Result<Plan, Invalid> {
    let op = match scope {
        Scope::This => Op::Delete {
            id: inst.id.clone(),
        },
        Scope::All => Op::Delete {
            id: need_master(master)?.id.clone(),
        },
        Scope::Following => {
            let m = need_master(master)?;
            if is_first(wall, m) {
                Op::Delete { id: m.id.clone() }
            } else {
                cut_op(inst, m)
            }
        }
    };
    Ok(Plan {
        ops: vec![op],
        rollback: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::model::from_google;

    fn local(l: &str) -> Time {
        Time::Local {
            local: l.into(),
            tz: "Europe/Berlin".into(),
        }
    }

    fn master() -> Master {
        Master {
            id: "m1".into(),
            rrule: vec![
                "RRULE:FREQ=WEEKLY;BYDAY=TU;COUNT=20".into(),
                "EXDATE;TZID=Europe/Berlin:20261201T100000".into(),
            ],
            start: local("2026-11-03T10:00:00"),
            end: local("2026-11-03T11:00:00"),
        }
    }

    /// Instance on 2026-12-15 (10:00 Berlin = 09:00Z).
    fn inst() -> (Event, (Time, Time)) {
        let g = json!({"id": "m1_20261215T090000Z", "recurringEventId": "m1", "summary": "Sync",
            "location": "Room 1",
            "start": {"dateTime": "2026-12-15T10:00:00+01:00", "timeZone": "Europe/Berlin"},
            "end": {"dateTime": "2026-12-15T11:00:00+01:00", "timeZone": "Europe/Berlin"},
            "attendees": [{"email": "a@example.com"}]});
        (from_google(&g).unwrap(), wall_of(&g).unwrap())
    }

    #[test]
    fn this_patches_the_instance() {
        let (e, w) = inst();
        let i = EventInput {
            summary: Some("New".into()),
            ..Default::default()
        };
        let p = plan_update(Scope::This, &e, &w, None, &i).unwrap();
        assert_eq!(
            p.ops,
            vec![Op::Patch {
                id: "m1_20261215T090000Z".into(),
                body: json!({"summary": "New"})
            }]
        );
        assert!(p.rollback.is_none());
        let d = plan_delete(Scope::This, &e, &w, None).unwrap();
        assert_eq!(d.ops, vec![Op::Delete { id: e.id.clone() }]);
    }

    #[test]
    fn all_applies_the_delta_to_the_master() {
        let (e, w) = inst();
        // Instance moved from 10:00 to 11:30 on the next day: +25.5 h.
        let i = EventInput {
            start: Some(local("2026-12-16T11:30")),
            ..Default::default()
        };
        let p = plan_update(Scope::All, &e, &w, Some(&master()), &i).unwrap();
        let Op::Patch { id, body } = &p.ops[0] else {
            panic!()
        };
        assert_eq!(id, "m1");
        assert_eq!(body["start"]["dateTime"], "2026-11-04T11:30:00");
        assert_eq!(body["start"]["timeZone"], "Europe/Berlin");
        assert_eq!(
            body["end"]["dateTime"], "2026-11-04T12:30:00",
            "duration kept"
        );
        // No time change: no start / end in the body.
        let i = EventInput {
            summary: Some("S".into()),
            ..Default::default()
        };
        let p = plan_update(Scope::All, &e, &w, Some(&master()), &i).unwrap();
        assert_eq!(
            p.ops,
            vec![Op::Patch {
                id: "m1".into(),
                body: json!({"summary": "S"})
            }]
        );
        let d = plan_delete(Scope::All, &e, &w, Some(&master())).unwrap();
        assert_eq!(d.ops, vec![Op::Delete { id: "m1".into() }]);
    }

    #[test]
    fn all_day_delta_in_days() {
        let m = Master {
            id: "m".into(),
            rrule: vec!["RRULE:FREQ=YEARLY".into()],
            start: Time::Date {
                date: "2020-12-24".into(),
            },
            end: Time::Date {
                date: "2020-12-25".into(),
            },
        };
        let w = (
            Time::Date {
                date: "2026-12-24".into(),
            },
            Time::Date {
                date: "2026-12-25".into(),
            },
        );
        let g = json!({"id": "m_20261224", "start": {"date": "2026-12-24"}, "end": {"date": "2026-12-25"}});
        let e = from_google(&g).unwrap();
        let i = EventInput {
            start: Some(Time::Date {
                date: "2026-12-26".into(),
            }),
            end: Some(Time::Date {
                date: "2026-12-28".into(),
            }),
            ..Default::default()
        };
        let p = plan_update(Scope::All, &e, &w, Some(&m), &i).unwrap();
        let Op::Patch { body, .. } = &p.ops[0] else {
            panic!()
        };
        assert_eq!(body["start"], json!({"date": "2020-12-26"}));
        assert_eq!(body["end"], json!({"date": "2020-12-28"}));
        // Following on an all-day series: UNTIL is a date.
        let mut m2 = m.clone();
        m2.start = Time::Date {
            date: "2020-12-24".into(),
        };
        let d = plan_delete(Scope::Following, &e, &w, Some(&m2)).unwrap();
        assert_eq!(
            d.ops,
            vec![Op::Patch {
                id: "m".into(),
                body: json!({"recurrence": ["RRULE:FREQ=YEARLY;UNTIL=20261223"]})
            }]
        );
    }

    #[test]
    fn following_is_patch_then_insert_with_rollback() {
        let (e, w) = inst();
        let i = EventInput {
            summary: Some("Renamed".into()),
            start: Some(local("2026-12-15T14:00")),
            ..Default::default()
        };
        let m = master();
        let p = plan_update(Scope::Following, &e, &w, Some(&m), &i).unwrap();
        assert_eq!(p.ops.len(), 2);
        assert_eq!(
            p.ops[0],
            Op::Patch {
                id: "m1".into(),
                body: json!({"recurrence": [
                    "RRULE:FREQ=WEEKLY;BYDAY=TU;UNTIL=20261215T085959Z",
                    "EXDATE;TZID=Europe/Berlin:20261201T100000"
                ]})
            }
        );
        let Op::Insert { body } = &p.ops[1] else {
            panic!()
        };
        assert_eq!(body["summary"], "Renamed");
        assert_eq!(body["location"], "Room 1");
        assert_eq!(body["start"]["dateTime"], "2026-12-15T14:00:00");
        assert_eq!(
            body["end"]["dateTime"], "2026-12-15T15:00:00",
            "duration kept"
        );
        assert_eq!(body["attendees"][0]["email"], "a@example.com");
        assert_eq!(body["recurrence"], json!(m.rrule));
        assert_eq!(
            p.rollback,
            Some(Op::Patch {
                id: "m1".into(),
                body: json!({"recurrence": m.rrule})
            })
        );
    }

    #[test]
    fn following_delete_is_only_the_cut() {
        let (e, w) = inst();
        let p = plan_delete(Scope::Following, &e, &w, Some(&master())).unwrap();
        assert_eq!(p.ops.len(), 1);
        assert!(matches!(&p.ops[0], Op::Patch { id, .. } if id == "m1"));
        assert!(p.rollback.is_none());
    }

    #[test]
    fn following_at_the_first_instance_is_the_whole_series() {
        let (e, _) = inst();
        let w = (local("2026-11-03T10:00:00"), local("2026-11-03T11:00:00"));
        let p = plan_delete(Scope::Following, &e, &w, Some(&master())).unwrap();
        assert_eq!(p.ops, vec![Op::Delete { id: "m1".into() }]);
        let i = EventInput {
            summary: Some("x".into()),
            ..Default::default()
        };
        let p = plan_update(Scope::Following, &e, &w, Some(&master()), &i).unwrap();
        assert_eq!(p.ops.len(), 1);
        assert!(p.rollback.is_none());
    }

    #[test]
    fn cut_rrule_replaces_until_and_count() {
        let l = vec![
            "RRULE:FREQ=DAILY;UNTIL=20300101T000000Z".to_string(),
            "RDATE:20270101".to_string(),
        ];
        assert_eq!(
            cut_rrule(&l, "20261215T085959Z"),
            vec!["RRULE:FREQ=DAILY;UNTIL=20261215T085959Z", "RDATE:20270101"]
        );
    }

    #[test]
    fn needs_a_master_and_a_scope() {
        let (e, w) = inst();
        assert!(plan_delete(Scope::All, &e, &w, None).is_err());
        assert!(plan_update(Scope::Following, &e, &w, None, &EventInput::default()).is_err());
        assert_eq!(Scope::parse("following"), Some(Scope::Following));
        assert_eq!(Scope::parse("x"), None);
    }
}
