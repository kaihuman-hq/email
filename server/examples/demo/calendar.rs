//! Fake Google Calendar API for the demo / mock mode (`docs/plans/v18-r2.md` D9), mounted on the
//! demo's `127.0.0.1:8098` listener next to `/cal.ics`: `POST /token`, `POST /revoke` and
//! `/calendar/v3/calendars/primary/events[/{id}]` (list with `singleEvents` expansion, get, insert,
//! patch, delete, `If-Match` -> 412). In memory only; the app never reaches real Google here.
//!
//! Simplifications: fixed UTC offsets (no DST) for the two zones used; recurrence understands
//! `FREQ=DAILY|WEEKLY`, `BYDAY` and `UNTIL` (not `COUNT` / `INTERVAL`); instance ids are
//! `<master>_<YYYYMMDD>`.
//!
//! `DEMO_CAL`: unset = connected, `readonly` = no account (set `GOOGLE_CALENDAR_ICAL_URL` to the
//! feed), `off` = not connected, `error` = connected but every Calendar call answers 500.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use email_server::calendar::oauth::{SCOPE, Secret};
use email_server::web::AppState;
use serde_json::{Value, json};

const ME: &str = "me@example.com";
const BASE: &str = "http://127.0.0.1:8098";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Connected,
    Readonly,
    Off,
    Error,
}

impl Mode {
    pub fn from_env() -> Self {
        match std::env::var("DEMO_CAL").as_deref() {
            Ok("readonly") => Self::Readonly,
            Ok("off") => Self::Off,
            Ok("error") => Self::Error,
            _ => Self::Connected,
        }
    }
}

/// `[calendar]` keys appended to the demo config (the table is already open there).
/// `PATH` stands in for client id / secret / token key: a demo-only dummy, the mock token
/// endpoint ignores it (`set_var` is unsafe, so the names must point at an env that is set).
pub fn config_keys() -> String {
    format!(
        "client_id_env = \"PATH\"\nclient_secret_env = \"PATH\"\ntoken_key_env = \"PATH\"\n\
         refresh_token_env = \"UNSET_DEMO_CAL_REFRESH\"\n\
         token_url = \"{BASE}/token\"\napi_base = \"{BASE}/calendar/v3\"\n\
         revoke_url = \"{BASE}/revoke\"\nauth_url = \"{BASE}/auth\"\n\
         public_origin = \"http://127.0.0.1:8099\"\n"
    )
}

/// Store the demo account (sealed under the dummy key) unless the mode is feed-only / off.
pub async fn connect(state: &AppState, mode: Mode) -> anyhow::Result<()> {
    if matches!(mode, Mode::Connected | Mode::Error) {
        email_server::calendar::store::put_account(
            state,
            &Secret::new("demo-refresh"),
            SCOPE,
            ME,
            "Europe/Berlin",
        )
        .await
        .map_err(|e| anyhow::anyhow!("demo calendar account: {e:?}"))?;
    }
    Ok(())
}

struct Fake {
    events: Vec<Value>,
    n: u64,
    mode: Mode,
    last_send_updates: Option<String>,
}

type Shared = Arc<Mutex<Fake>>;

pub fn router(mode: Mode) -> Router {
    let st: Shared = Arc::new(Mutex::new(Fake {
        events: seed(now_day()),
        n: 0,
        mode,
        last_send_updates: None,
    }));
    Router::new()
        .route("/token", post(token))
        .route("/revoke", post(|| async { StatusCode::OK }))
        .route("/debug/send-updates", get(last))
        .route("/calendar/v3/calendars/primary/events", any(collection))
        .route("/calendar/v3/calendars/primary/events/{id}", any(item))
        .with_state(st)
}

async fn token() -> Json<Value> {
    Json(json!({"access_token": "demo-access", "expires_in": 3600}))
}

/// The last `sendUpdates` value a write carried (for checks while testing by hand).
async fn last(State(st): State<Shared>) -> Json<Value> {
    Json(json!({"sendUpdates": st.lock().unwrap().last_send_updates}))
}

// ---- time helpers -------------------------------------------------------------------------

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn date_str(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

fn compact(day: i64) -> String {
    date_str(day).replace('-', "")
}

fn weekday(day: i64) -> i64 {
    (day + 4).rem_euclid(7) // 0 = Sunday
}

/// Fixed offsets in minutes (no DST) for the zones the demo uses.
fn offset_min(tz: &str) -> i64 {
    match tz {
        "Europe/Berlin" => 60,
        "America/New_York" => -300,
        _ => 0,
    }
}

fn offset_str(min: i64) -> String {
    let (s, a) = if min < 0 { ('-', -min) } else { ('+', min) };
    format!("{s}{:02}:{:02}", a / 60, a % 60)
}

fn now_day() -> i64 {
    // "Today" in Berlin (UTC+1, see `offset_min`).
    (email_server::db::now_unix() + 3600).div_euclid(86_400)
}

fn num(s: &str) -> Option<i64> {
    s.parse().ok()
}

/// `YYYY-MM-DD` -> days since epoch.
fn parse_day(s: &str) -> Option<i64> {
    Some(days_from_civil(
        num(s.get(0..4)?)?,
        num(s.get(5..7)?)?,
        num(s.get(8..10)?)?,
    ))
}

/// Wall minutes since the epoch of `YYYY-MM-DD[THH:MM...]`.
fn local_min(s: &str) -> Option<i64> {
    let d = parse_day(s)?;
    let hm = match s.get(11..16) {
        Some(t) => num(t.get(0..2)?)? * 60 + num(t.get(3..5)?)?,
        None => 0,
    };
    Some(d * 1440 + hm)
}

fn local_str(min: i64) -> String {
    let (day, rem) = (min.div_euclid(1440), min.rem_euclid(1440));
    format!("{}T{:02}:{:02}:00", date_str(day), rem / 60, rem % 60)
}

/// UTC seconds of a Google endpoint (`dateTime` with offset or `Z`, or `date` as UTC midnight).
fn endpoint_ts(e: &Value) -> Option<i64> {
    if let Some(d) = e.get("date").and_then(Value::as_str) {
        return Some(parse_day(d)? * 86_400);
    }
    let s = e.get("dateTime")?.as_str()?;
    let wall = local_min(s)? * 60 + num(s.get(17..19).unwrap_or("0"))?;
    let off = match s.get(19..) {
        Some(o) if o.len() >= 6 && (o.starts_with('+') || o.starts_with('-')) => {
            let m = num(&o[1..3])? * 60 + num(&o[4..6])?;
            if o.starts_with('-') { -m } else { m }
        }
        _ => 0,
    };
    Some(wall - off * 60)
}

fn timed(day: i64, h: i64, m: i64, dur: i64, tz: &str) -> (Value, Value) {
    let s = day * 1440 + h * 60 + m;
    let off = offset_str(offset_min(tz));
    (
        json!({"dateTime": format!("{}{off}", local_str(s)), "timeZone": tz}),
        json!({"dateTime": format!("{}{off}", local_str(s + dur)), "timeZone": tz}),
    )
}

// ---- seed ---------------------------------------------------------------------------------

fn base(id: &str, summary: &str, (start, end): (Value, Value)) -> Value {
    json!({
        "id": id, "etag": format!("\"e-{id}-0\""), "status": "confirmed", "summary": summary,
        "iCalUID": format!("{id}@google.example"),
        "htmlLink": format!("https://www.google.com/calendar/event?eid={id}"),
        "start": start, "end": end,
        "organizer": {"email": ME, "self": true}
    })
}

fn guest(email: &str, name: &str, status: &str) -> Value {
    json!({"email": email, "displayName": name, "responseStatus": status})
}

fn me(status: &str) -> Value {
    json!({"email": ME, "self": true, "responseStatus": status})
}

fn set(v: &mut Value, k: &str, x: Value) {
    v[k] = x;
}

fn all_day(first: i64, end_excl: i64) -> (Value, Value) {
    (
        json!({"date": date_str(first)}),
        json!({"date": date_str(end_excl)}),
    )
}

/// Events relative to `t` (today, a day number), per D9.
fn seed(t: i64) -> Vec<Value> {
    let berlin = "Europe/Berlin";
    let mut v = Vec::new();
    // Three overlapping meetings.
    v.push(base("standup", "Standup", timed(t, 9, 0, 60, berlin)));
    let mut e = base("review", "Design review", timed(t, 9, 30, 60, berlin));
    set(&mut e, "location", json!("Room 4"));
    v.push(e);
    let mut e = base("oneone", "1:1 with Ana", timed(t, 9, 45, 30, berlin));
    set(
        &mut e,
        "attendees",
        json!([
            me("accepted"),
            guest("ana@team.example", "Ana Example", "accepted")
        ]),
    );
    v.push(e);
    // A 15 minute event, one across midnight, all-day, a 3-day trip.
    v.push(base(
        "coffee",
        "Coffee with Noor",
        timed(t, 14, 0, 15, berlin),
    ));
    v.push(base(
        "release",
        "Release night",
        timed(t + 1, 22, 0, 180, berlin),
    ));
    v.push(base("holiday", "Company holiday", all_day(t + 2, t + 3)));
    let mut e = base("trip", "Trip to Lisbon", all_day(t + 4, t + 7));
    set(&mut e, "location", json!("Lisbon"));
    v.push(e);
    // Weekly series (Tuesday-ish: the weekday of its first day) with one moved instance.
    let s = t - 14;
    let mut m = base("weekly", "Weekly sync", timed(s, 11, 0, 30, berlin));
    let wd = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"][weekday(s) as usize];
    set(
        &mut m,
        "recurrence",
        json!([format!("RRULE:FREQ=WEEKLY;BYDAY={wd}")]),
    );
    v.push(m);
    let next = s + 7 * ((t - s + 6) / 7);
    let mut x = base(
        &format!("weekly_{}", compact(next)),
        "Weekly sync (moved)",
        timed(next, 15, 0, 30, berlin),
    );
    set(&mut x, "recurringEventId", json!("weekly"));
    set(
        &mut x,
        "originalStartTime",
        timed(next, 11, 0, 30, berlin).0,
    );
    v.push(x);
    // Weekday series with one exception (renamed, longer).
    let mon = t - weekday(t - 1) - 7; // a Monday a week or more back
    let mut m = base("focus", "Focus block", timed(mon, 8, 0, 45, berlin));
    set(
        &mut m,
        "recurrence",
        json!(["RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"]),
    );
    v.push(m);
    let fday = (t..t + 7)
        .find(|d| (1..=5).contains(&weekday(*d)))
        .unwrap_or(t);
    let mut x = base(
        &format!("focus_{}", compact(fday)),
        "Workshop (replaces focus)",
        timed(fday, 8, 0, 120, berlin),
    );
    set(&mut x, "recurringEventId", json!("focus"));
    set(&mut x, "originalStartTime", timed(fday, 8, 0, 45, berlin).0);
    v.push(x);
    // Invitation awaiting an answer, a declined one.
    let mut e = base(
        "roadmap",
        "Roadmap workshop",
        timed(t + 1, 13, 0, 90, berlin),
    );
    set(
        &mut e,
        "organizer",
        json!({"email": "priya@work.example", "displayName": "Priya Example"}),
    );
    set(
        &mut e,
        "attendees",
        json!([
            guest("priya@work.example", "Priya Example", "accepted"),
            me("needsAction")
        ]),
    );
    v.push(e);
    let mut e = base("vendor", "Vendor demo", timed(t + 2, 16, 0, 60, berlin));
    set(&mut e, "organizer", json!({"email": "lena@vendor.example"}));
    set(
        &mut e,
        "attendees",
        json!([
            guest("lena@vendor.example", "Lena Example", "accepted"),
            me("declined")
        ]),
    );
    v.push(e);
    // Four guests in mixed states.
    let mut e = base(
        "offsite",
        "Offsite planning",
        timed(t + 3, 10, 0, 90, berlin),
    );
    set(
        &mut e,
        "attendees",
        json!([
            me("accepted"),
            guest("ana@team.example", "Ana Example", "accepted"),
            guest("ben@team.example", "Ben Example", "declined"),
            guest("chen@team.example", "Chen Example", "tentative"),
            guest("dara@team.example", "Dara Example", "needsAction")
        ]),
    );
    v.push(e);
    // Meet event, other zone.
    let mut e = base(
        "interview",
        "Interview: Sam K.",
        timed(t + 3, 15, 0, 45, berlin),
    );
    set(
        &mut e,
        "hangoutLink",
        json!("https://meet.google.com/abc-defg-hij"),
    );
    v.push(e);
    v.push(base(
        "nyc",
        "NYC partner call",
        timed(t + 1, 11, 0, 60, "America/New_York"),
    ));
    // Twelve events on one day (month overflow).
    for i in 0..12 {
        v.push(base(
            &format!("busy{i}"),
            &format!("Busy day {}", i + 1),
            timed(t + 9, 7 + i, 0, 45, berlin),
        ));
    }
    v
}

// ---- recurrence ---------------------------------------------------------------------------

fn rule_of(master: &Value) -> Option<String> {
    master
        .get("recurrence")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .find_map(|l| l.strip_prefix("RRULE:"))
        .map(str::to_string)
}

fn is_master(e: &Value) -> bool {
    // `recurrence: []` is a plain event (Google drops an empty list).
    e.get("recurrence")
        .and_then(Value::as_array)
        .is_some_and(|r| !r.is_empty())
}

/// The instance of `master` on `day`, or `None` when the rule skips it.
fn instance(master: &Value, day: i64) -> Option<Value> {
    let rule = rule_of(master)?;
    let first = master["start"]
        .get("dateTime")
        .or_else(|| master["start"].get("date"))?
        .as_str()?;
    let start_day = parse_day(first)?;
    if day < start_day {
        return None;
    }
    let parts: HashMap<&str, &str> = rule.split(';').filter_map(|p| p.split_once('=')).collect();
    // UNTIL is an instant (`YYYYMMDDTHHMMSSZ`) or a whole day (`YYYYMMDD`); compare instance starts with it.
    if let Some(u) = parts.get("UNTIL")
        && let Some(ud) = u.get(0..8).and_then(|s| {
            Some(days_from_civil(
                num(s.get(0..4)?)?,
                num(s.get(4..6)?)?,
                num(s.get(6..8)?)?,
            ))
        })
    {
        let until = match u.get(9..15) {
            Some(t) => {
                ud * 86_400
                    + num(&t[0..2]).unwrap_or(0) * 3600
                    + num(&t[2..4]).unwrap_or(0) * 60
                    + num(&t[4..6]).unwrap_or(0)
            }
            None => (ud + 1) * 86_400 - 1,
        };
        let inst = endpoint_ts(&master["start"]).unwrap_or(start_day * 86_400)
            + (day - start_day) * 86_400;
        if inst > until {
            return None;
        }
    }
    let ok = match parts.get("FREQ").copied() {
        Some("DAILY") => true,
        Some("WEEKLY") => {
            let wd = weekday(day);
            match parts.get("BYDAY") {
                Some(l) => l
                    .split(',')
                    .any(|d| ["SU", "MO", "TU", "WE", "TH", "FR", "SA"][wd as usize] == d),
                None => wd == weekday(start_day),
            }
        }
        _ => false,
    };
    if !ok {
        return None;
    }
    let mut x = master.clone();
    let id = master["id"].as_str()?.to_string();
    x["id"] = json!(format!("{id}_{}", compact(day)));
    x["etag"] = json!(format!("\"e-{id}-{}\"", compact(day)));
    x["recurringEventId"] = json!(id);
    x.as_object_mut()?.remove("recurrence");
    let shift = (day - start_day) * 1440;
    for k in ["start", "end"] {
        let e = &mut x[k];
        if let Some(d) = e.get("date").and_then(Value::as_str).and_then(parse_day) {
            e["date"] = json!(date_str(d + (day - start_day)));
        } else if let Some(s) = e["dateTime"].as_str().map(str::to_string) {
            let tz = e["timeZone"].as_str().unwrap_or("").to_string();
            let l = local_min(&s)? + shift;
            e["dateTime"] = json!(format!("{}{}", local_str(l), offset_str(offset_min(&tz))));
        }
    }
    x["originalStartTime"] = x["start"].clone();
    Some(x)
}

/// Add the zone offset to bare wall times (Google answers with offsets).
fn normalise(v: &mut Value) {
    for k in ["start", "end"] {
        let tz = v[k]["timeZone"].as_str().unwrap_or("").to_string();
        if let Some(dt) = v[k]["dateTime"].as_str().filter(|d| d.len() == 19) {
            v[k]["dateTime"] = json!(format!("{dt}{}", offset_str(offset_min(&tz))));
        }
    }
}

/// What Google adds to a written event: zone offsets, guest states, a Meet link on request.
fn finish(e: &mut Value, n: u64, q: &HashMap<String, String>) {
    normalise(e);
    if let Some(a) = e["attendees"].as_array_mut() {
        for g in a.iter_mut() {
            if g.get("responseStatus").is_none() {
                g["responseStatus"] = json!("needsAction");
            }
        }
    }
    if e.pointer("/conferenceData/createRequest").is_some()
        && q.contains_key("conferenceDataVersion")
    {
        let link = format!("https://meet.google.com/mck-{n:04}-dmo");
        e["hangoutLink"] = json!(link);
        e["conferenceData"] = json!({"entryPoints": [{"entryPointType": "video", "uri": link}]});
    }
}

impl Fake {
    fn find(&self, id: &str) -> Option<usize> {
        self.events.iter().position(|e| e["id"] == id)
    }

    /// A stored resource, or an instance computed from its master.
    fn resolve(&self, id: &str) -> Option<Value> {
        if let Some(i) = self.find(id) {
            return Some(self.events[i].clone());
        }
        let (m, d) = id.rsplit_once('_')?;
        let master = &self.events[self.find(m)?];
        instance(
            master,
            parse_day(&format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8]))?,
        )
    }

    /// Store an instance as its own (exception) resource so it can change; index of `id`.
    fn ensure(&mut self, id: &str) -> Option<usize> {
        if let Some(i) = self.find(id) {
            return Some(i);
        }
        let v = self.resolve(id)?;
        self.events.push(v);
        Some(self.events.len() - 1)
    }

    fn etag(&mut self, id: &str) -> String {
        self.n += 1;
        format!("\"e-{id}-m{}\"", self.n)
    }

    fn list(&self, from: i64, to: i64) -> Vec<Value> {
        let mut out = Vec::new();
        let (d0, d1) = (from.div_euclid(86_400) - 2, to.div_euclid(86_400) + 2);
        for e in &self.events {
            if is_master(e) {
                for day in d0..=d1.min(d0 + 400) {
                    let key = format!("{}_{}", e["id"].as_str().unwrap_or(""), compact(day));
                    if self.find(&key).is_none()
                        && let Some(x) = instance(e, day)
                    {
                        out.push(x);
                    }
                }
            } else {
                out.push(e.clone());
            }
        }
        out.retain(|e| {
            let (Some(s), Some(en)) = (endpoint_ts(&e["start"]), endpoint_ts(&e["end"])) else {
                return false;
            };
            e["status"] != "cancelled" && s < to && en.max(s + 1) > from
        });
        out.sort_by_key(|e| endpoint_ts(&e["start"]));
        out
    }
}

// ---- handlers -----------------------------------------------------------------------------

fn failure(status: StatusCode, reason: &str) -> Response {
    (
        status,
        Json(json!({"error": {"errors": [{"reason": reason}], "message": "demo"}})),
    )
        .into_response()
}

fn stale(h: &HeaderMap, e: &Value) -> bool {
    h.get("if-match")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|m| m != "*" && Some(m) != e["etag"].as_str())
}

async fn collection(
    State(st): State<Shared>,
    method: axum::http::Method,
    Query(q): Query<HashMap<String, String>>,
    body: Option<Json<Value>>,
) -> Response {
    let mut f = st.lock().unwrap();
    if f.mode == Mode::Error {
        return failure(StatusCode::INTERNAL_SERVER_ERROR, "backendError");
    }
    match method {
        axum::http::Method::GET => {
            let ts = |k: &str| q.get(k).and_then(|s| endpoint_ts(&json!({"dateTime": s})));
            let (from, to) = (
                ts("timeMin").unwrap_or(0),
                ts("timeMax").unwrap_or(i64::MAX),
            );
            Json(json!({"items": f.list(from, to)})).into_response()
        }
        axum::http::Method::POST => {
            let Some(Json(Value::Object(b))) = body else {
                return failure(StatusCode::BAD_REQUEST, "invalid");
            };
            if !b.contains_key("start") || !b.contains_key("end") {
                return failure(StatusCode::BAD_REQUEST, "required");
            }
            f.n += 1;
            let id = format!("mock{}", f.n);
            let mut e = base(&id, "", (json!(null), json!(null)));
            f.last_send_updates = q.get("sendUpdates").cloned();
            e.as_object_mut().unwrap().extend(b);
            e["id"] = json!(id);
            finish(&mut e, f.n, &q);
            f.events.push(e.clone());
            Json(e).into_response()
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

async fn item(
    State(st): State<Shared>,
    method: axum::http::Method,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Option<Json<Value>>,
) -> Response {
    let mut f = st.lock().unwrap();
    if f.mode == Mode::Error {
        return failure(StatusCode::INTERNAL_SERVER_ERROR, "backendError");
    }
    match method {
        axum::http::Method::GET => match f.resolve(&id) {
            Some(e) => Json(e).into_response(),
            None => failure(StatusCode::NOT_FOUND, "notFound"),
        },
        axum::http::Method::PATCH | axum::http::Method::DELETE => {
            let Some(cur) = f.resolve(&id) else {
                return failure(StatusCode::NOT_FOUND, "notFound");
            };
            if stale(&headers, &cur) {
                return failure(StatusCode::PRECONDITION_FAILED, "conditionNotMet");
            }
            f.last_send_updates = q.get("sendUpdates").cloned();
            let Some(i) = f.ensure(&id) else {
                return failure(StatusCode::NOT_FOUND, "notFound");
            };
            if method == axum::http::Method::DELETE {
                if f.events[i].get("recurringEventId").is_some() {
                    // An instance: keep a cancelled marker so the series skips it.
                    f.events[i]["status"] = json!("cancelled");
                } else {
                    f.events.remove(i);
                    let prefix = format!("{id}_");
                    f.events
                        .retain(|e| !e["id"].as_str().is_some_and(|x| x.starts_with(&prefix)));
                }
                return StatusCode::NO_CONTENT.into_response();
            }
            let Some(Json(Value::Object(b))) = body else {
                return failure(StatusCode::BAD_REQUEST, "invalid");
            };
            let tag = f.etag(&id);
            let n = f.n;
            let e = &mut f.events[i];
            e.as_object_mut().unwrap().extend(b);
            e["etag"] = json!(tag);
            finish(e, n, &q);
            Json(e.clone()).into_response()
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_series_with_exception_and_day_math() {
        let t = days_from_civil(2026, 12, 8);
        assert_eq!(weekday(t), 2); // Tuesday
        let f = Fake {
            events: seed(t),
            n: 0,
            mode: Mode::Connected,
            last_send_updates: None,
        };
        let l = f.list(t * 86_400, (t + 14) * 86_400);
        let weekly: Vec<_> = l
            .iter()
            .filter(|e| e["recurringEventId"] == "weekly")
            .collect();
        assert_eq!(weekly.len(), 2);
        assert!(weekly.iter().any(|e| e["summary"] == "Weekly sync (moved)"));
        assert!(
            l.iter()
                .filter(|e| e["id"].as_str().unwrap().starts_with("busy"))
                .count()
                == 12
        );
        // Patching an instance stores an exception that replaces the expanded one.
        let mut f = f;
        let id = weekly[1]["id"].as_str().unwrap().to_string();
        let i = f.ensure(&id).unwrap();
        f.events[i]["summary"] = json!("X");
        let again = f.list(t * 86_400, (t + 14) * 86_400);
        assert_eq!(again.iter().filter(|e| e["id"] == id.as_str()).count(), 1);
    }
}
