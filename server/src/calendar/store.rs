//! Calendar service: month cache over Google (read), write-through (create / update / delete /
//! RSVP), account helpers for the connect flow. Google is the truth; `cal_events` is a cache.

use std::collections::HashSet;
use std::sync::Mutex;

use serde_json::{Value, json};

use super::google::{Client, GoogleError};
use super::model::{self, Event, EventInput, from_google, to_google, valid_id};
use super::oauth::Secret;
use super::recur::{self, Master, Op, Plan, Scope};
use super::{
    Source, access_token, civil_from_days, days_from_civil, drop_token, source_with, urlencode,
};
use crate::config::CalendarConfig;
use crate::db::calendar as dbc;
use crate::db::now_unix;
use crate::web::AppState;
use crate::web::sse::UiEvent;

/// A month older than this is served at once and refreshed in the background.
pub const STALE_SECS: i64 = 60;
/// Largest `[from, to)` a request may cover.
pub const MAX_RANGE: i64 = 100 * 86_400;

/// A failure, mapped to the JSON errors of `docs/workflow-api.md` by the routes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalErr {
    Invalid(String),
    ReadOnly,
    NotConnected,
    Changed,
    NotFound,
    /// Short reason code only.
    Google(String),
    Internal,
}

impl From<crate::db::DbError> for CalErr {
    fn from(e: crate::db::DbError) -> Self {
        tracing::warn!(error = %e, "calendar db failed");
        CalErr::Internal
    }
}

fn inv(e: model::Invalid) -> CalErr {
    CalErr::Invalid(e.0.to_string())
}

#[derive(Debug)]
pub struct Listing {
    pub connected: bool,
    pub writable: bool,
    pub tz: String,
    pub synced_at: Option<i64>,
    pub stale: bool,
    pub events: Vec<Event>,
}

/// Months being refreshed in the background: (api_base, window start).
static INFLIGHT: Mutex<Option<HashSet<(String, i64)>>> = Mutex::new(None);

fn env_lookup(k: &str) -> Option<String> {
    std::env::var(k).ok()
}

/// The source in use and the stored account zone.
pub async fn load_source(state: &AppState) -> (Source, String) {
    let acct = state.db.call(|c| dbc::account_get(c)).await.ok().flatten();
    let tz = acct.as_ref().map(|a| a.tz.clone()).unwrap_or_default();
    (
        source_with(&state.cfg.calendar, acct.as_ref(), &env_lookup),
        tz,
    )
}

fn emit(state: &AppState) {
    let _ = state.ui_tx.send(UiEvent::CalChanged);
}

fn gerr(cfg: &CalendarConfig, src: &Source, e: GoogleError) -> CalErr {
    match (e.status, e.reason.as_str()) {
        (412, _) => CalErr::Changed,
        (404 | 410, _) => CalErr::NotFound,
        (0, "bad_id") => CalErr::Invalid("bad id".into()),
        (401, _) => {
            drop_token(cfg, src);
            CalErr::Google("unauthorized".into())
        }
        (_, r) => CalErr::Google(r.to_string()),
    }
}

async fn token(cfg: &CalendarConfig, src: &Source) -> Result<String, CalErr> {
    access_token(cfg, src)
        .await
        .map_err(|_| CalErr::Google("token".into()))
}

// ---- month windows ----

fn month_start(ts: i64) -> i64 {
    let (y, m, _) = civil_from_days(ts.div_euclid(86_400));
    days_from_civil(y, m, 1) * 86_400
}

fn next_month(ms: i64) -> i64 {
    let (y, m, _) = civil_from_days(ms.div_euclid(86_400));
    let (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    days_from_civil(y, m, 1) * 86_400
}

/// The cache windows (UTC month padded by one day each side) that cover `[from, to)`.
pub fn windows(from: i64, to: i64) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let mut ms = month_start(from);
    while ms < to {
        let nx = next_month(ms);
        out.push((ms - 86_400, nx + 86_400));
        ms = nx;
    }
    out
}

// ---- read ----

pub async fn events(state: &AppState, from: i64, to: i64, fresh: bool) -> Result<Listing, CalErr> {
    if to.checked_sub(from).is_none_or(|d| d <= 0 || d > MAX_RANGE) {
        return Err(CalErr::Invalid("range".into()));
    }
    let (src, tz) = load_source(state).await;
    let cfg = &state.cfg.calendar;
    match &src {
        Source::Off => {
            return Ok(Listing {
                connected: false,
                writable: false,
                tz,
                synced_at: None,
                stale: false,
                events: vec![],
            });
        }
        Source::Feed(_) => {
            let events = feed_events(cfg)
                .await?
                .into_iter()
                .filter(|e| e.start_ts < to && e.end_ts.max(e.start_ts + 1) > from)
                .collect();
            return Ok(Listing {
                connected: false,
                writable: false,
                tz,
                synced_at: Some(now_unix()),
                stale: false,
                events,
            });
        }
        _ => {}
    }
    let wins = windows(from, to);
    let ws = wins.clone();
    let ages = state
        .db
        .call(move |c| {
            ws.iter()
                .map(|w| dbc::window_get(c, w.0, w.1))
                .collect::<Result<Vec<_>, _>>()
        })
        .await?;
    let now = now_unix();
    let mut stale = false;
    for (w, at) in wins.iter().zip(ages) {
        match at {
            Some(t) if !fresh && now - t <= STALE_SECS => {}
            Some(t) if !fresh && now - t > STALE_SECS => {
                stale = true;
                spawn_refresh(state, &src, *w);
            }
            _ => {
                fetch_month(state, &src, *w).await?;
            }
        }
    }
    let ws = wins.clone();
    let (events, synced_at) = state
        .db
        .call(move |c| {
            let ev = dbc::events_range(c, from, to)?;
            let mut min: Option<i64> = None;
            for w in &ws {
                if let Some(t) = dbc::window_get(c, w.0, w.1)? {
                    min = Some(min.map_or(t, |m| m.min(t)));
                }
            }
            Ok((ev, min))
        })
        .await?;
    Ok(Listing {
        connected: src.connected(),
        writable: src.writable(),
        tz,
        synced_at,
        stale,
        events,
    })
}

/// Fetch one window from Google and replace it in the cache; true when the data changed.
async fn fetch_month(state: &AppState, src: &Source, w: (i64, i64)) -> Result<bool, CalErr> {
    let cfg = &state.cfg.calendar;
    let tok = token(cfg, src).await?;
    let raw = Client::new(cfg)
        .list(&tok, w.0, w.1)
        .await
        .map_err(|e| gerr(cfg, src, e))?;
    let evs: Vec<Event> = raw.iter().filter_map(from_google).collect();
    let now = now_unix();
    Ok(state
        .db
        .call(move |c| {
            let before = dbc::events_range(c, w.0, w.1)?;
            dbc::replace_window(c, w.0, w.1, &evs, now)?;
            Ok(dbc::events_range(c, w.0, w.1)? != before)
        })
        .await?)
}

fn spawn_refresh(state: &AppState, src: &Source, w: (i64, i64)) {
    let key = (state.cfg.calendar.api_base.clone(), w.0);
    {
        let mut g = INFLIGHT.lock().unwrap();
        if !g.get_or_insert_default().insert(key.clone()) {
            return;
        }
    }
    let (state, src) = (state.clone(), src.clone());
    tokio::spawn(async move {
        let r = fetch_month(&state, &src, w).await;
        if let Some(s) = INFLIGHT.lock().unwrap().as_mut() {
            s.remove(&key);
        }
        match r {
            Ok(true) => emit(&state),
            Ok(false) => {}
            Err(e) => tracing::warn!(error = ?e, "calendar refresh failed"),
        }
    });
}

/// Feed events as `Event`s (read-only; times as the feed shows them, `Z` shifted by the offset).
async fn feed_events(cfg: &CalendarConfig) -> Result<Vec<Event>, CalErr> {
    let agenda = super::agenda(cfg)
        .await
        .map_err(|_| CalErr::Google("feed".into()))?;
    let off = i64::from(cfg.ical_offset_minutes) * 60;
    let mut out = Vec::new();
    for (i, a) in agenda.iter().enumerate() {
        let Some(day) = model::parse_date(&a.day) else {
            continue;
        };
        let hm = |s: &Option<String>| -> Option<i64> {
            let s = s.as_deref()?;
            Some(s.get(0..2)?.parse::<i64>().ok()? * 3600 + s.get(3..5)?.parse::<i64>().ok()? * 60)
        };
        let (all_day, start, end, sd, ed) = match hm(&a.start) {
            Some(s) => {
                let st = day * 86_400 + s - off;
                let en = hm(&a.end).map_or(st + 3600, |e| (day * 86_400 + e - off).max(st));
                (false, st, en, None, None)
            }
            None => {
                let (y, m, d) = civil_from_days(day + 1);
                (
                    true,
                    day * 86_400,
                    (day + 1) * 86_400,
                    Some(a.day.clone()),
                    Some(format!("{y:04}-{m:02}-{d:02}")),
                )
            }
        };
        out.push(Event {
            id: format!("feed{i}"),
            etag: String::new(),
            recurring_id: None,
            ical_uid: format!("feed{i}"),
            all_day,
            start_ts: start,
            end_ts: end,
            start_date: sd,
            end_date: ed,
            tz: String::new(),
            status: "confirmed".into(),
            summary: a.summary.clone(),
            location: a.location.clone(),
            description: String::new(),
            html_link: String::new(),
            meet_link: String::new(),
            organizer: String::new(),
            is_organizer: false,
            my_status: String::new(),
            attendees: vec![],
            rrule: vec![],
            color: String::new(),
        });
    }
    Ok(out)
}

async fn cached_or_get(
    state: &AppState,
    src: &Source,
    client: &Client,
    tok: &str,
    id: &str,
) -> Result<Event, CalErr> {
    let i = id.to_string();
    if let Some(e) = state.db.call(move |c| dbc::event_get(c, &i)).await? {
        return Ok(e);
    }
    let raw = client
        .get(tok, id)
        .await
        .map_err(|e| gerr(&state.cfg.calendar, src, e))?;
    from_google(&raw).ok_or(CalErr::NotFound)
}

fn recurrence_of(raw: &Value) -> Vec<String> {
    raw["recurrence"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l.as_str().map(str::to_string))
        .collect()
}

/// One event; instances of a series carry the master's `rrule` (lazy fetch).
pub async fn get_one(state: &AppState, id: &str) -> Result<Event, CalErr> {
    if !valid_id(id) {
        return Err(CalErr::Invalid("bad id".into()));
    }
    let (src, _) = load_source(state).await;
    let cfg = &state.cfg.calendar;
    match &src {
        Source::Off => return Err(CalErr::NotFound),
        Source::Feed(_) => {
            return feed_events(cfg)
                .await?
                .into_iter()
                .find(|e| e.id == id)
                .ok_or(CalErr::NotFound);
        }
        _ => {}
    }
    let tok = token(cfg, &src).await?;
    let client = Client::new(cfg);
    let mut ev = cached_or_get(state, &src, &client, &tok, id).await?;
    if let Some(m) = ev.recurring_id.clone() {
        let raw = client.get(&tok, &m).await.map_err(|e| gerr(cfg, &src, e))?;
        ev.rrule = recurrence_of(&raw);
    }
    Ok(ev)
}

// ---- write ----

struct W {
    src: Source,
    client: Client,
    tok: String,
}

async fn writer(state: &AppState) -> Result<W, CalErr> {
    let (src, _) = load_source(state).await;
    match src {
        Source::Off => return Err(CalErr::NotConnected),
        Source::Feed(_) | Source::Legacy(_) => return Err(CalErr::ReadOnly),
        Source::Connected { .. } => {}
    }
    let cfg = &state.cfg.calendar;
    let tok = token(cfg, &src).await?;
    Ok(W {
        client: Client::new(cfg),
        src,
        tok,
    })
}

/// Drop the cached windows from `ts` on (0 = all): the next read refetches them.
async fn invalidate(state: &AppState, ts: i64) -> Result<(), CalErr> {
    Ok(state
        .db
        .call(move |c| dbc::windows_delete_from(c, ts))
        .await?)
}

async fn upsert(state: &AppState, res: &Value) -> Result<Event, CalErr> {
    let mut ev = from_google(res).ok_or_else(|| CalErr::Google("bad_response".into()))?;
    let cached = Event {
        rrule: vec![],
        ..ev.clone()
    };
    let now = now_unix();
    state
        .db
        .call(move |c| dbc::event_upsert(c, &cached, now))
        .await?;
    ev.rrule = recurrence_of(res);
    Ok(ev)
}

pub async fn create(state: &AppState, input: EventInput, notify: bool) -> Result<Event, CalErr> {
    let w = writer(state).await?;
    if input.start.is_none() || input.end.is_none() {
        return Err(CalErr::Invalid("start and end are required".into()));
    }
    let body = to_google(&input).map_err(inv)?;
    let cfg = &state.cfg.calendar;
    let res = w
        .client
        .insert(&w.tok, &body, notify)
        .await
        .map_err(|e| gerr(cfg, &w.src, e))?;
    let ev = if input.rrule.as_ref().is_some_and(|r| !r.is_empty()) {
        invalidate(state, 0).await?;
        let mut ev = from_google(&res).ok_or_else(|| CalErr::Google("bad_response".into()))?;
        ev.rrule = recurrence_of(&res);
        ev
    } else {
        upsert(state, &res).await?
    };
    emit(state);
    Ok(ev)
}

fn single(inst: &Event, scope: Scope) -> bool {
    inst.recurring_id.is_none() || scope == Scope::This
}

async fn master_plan_inputs(
    w: &W,
    cfg: &CalendarConfig,
    inst: &Event,
) -> Result<((model::Time, model::Time), Master), CalErr> {
    let ge = |e| gerr(cfg, &w.src, e);
    let raw = w.client.get(&w.tok, &inst.id).await.map_err(ge)?;
    let wall =
        recur::wall_of(&raw).ok_or_else(|| CalErr::Invalid("event has no time zone".into()))?;
    let mid = inst.recurring_id.clone().ok_or(CalErr::Internal)?;
    let m = w.client.get(&w.tok, &mid).await.map_err(ge)?;
    let (start, end) =
        recur::wall_of(&m).ok_or_else(|| CalErr::Invalid("series has no time zone".into()))?;
    Ok((
        wall,
        Master {
            id: mid,
            rrule: recurrence_of(&m),
            start,
            end,
        },
    ))
}

/// Run a plan; `etag` guards the op on the instance only. A failing later op runs the rollback.
async fn run(
    w: &W,
    plan: &Plan,
    inst_id: &str,
    etag: Option<&str>,
    notify: bool,
) -> Result<Option<Value>, GoogleError> {
    let mut last = None;
    for (i, op) in plan.ops.iter().enumerate() {
        match exec(w, op, inst_id, etag, notify).await {
            Ok(v) => {
                if v.is_some() {
                    last = v;
                }
            }
            Err(e) => {
                if i > 0
                    && let Some(rb) = &plan.rollback
                    && exec(w, rb, inst_id, None, false).await.is_err()
                {
                    return Err(GoogleError {
                        status: e.status,
                        reason: "rollback_failed".into(),
                    });
                }
                return Err(e);
            }
        }
    }
    Ok(last)
}

async fn exec(
    w: &W,
    op: &Op,
    inst_id: &str,
    etag: Option<&str>,
    notify: bool,
) -> Result<Option<Value>, GoogleError> {
    let guard = |id: &str| if id == inst_id { etag } else { None };
    match op {
        Op::Patch { id, body } => w
            .client
            .patch(&w.tok, id, body, guard(id), notify)
            .await
            .map(Some),
        Op::Insert { body } => w.client.insert(&w.tok, body, notify).await.map(Some),
        Op::Delete { id } => match w.client.delete(&w.tok, id, guard(id), notify).await {
            Err(e) if e.status == 410 => Ok(None),
            r => r.map(|()| None),
        },
    }
}

/// After a 412 the month is stale: drop its windows so the next read refetches (a series:
/// every window, its other instances may have changed too).
async fn changed(state: &AppState, inst: &Event) -> CalErr {
    let from = if inst.recurring_id.is_some() {
        0
    } else {
        inst.start_ts - 86_400
    };
    let _ = invalidate(state, from).await;
    emit(state);
    CalErr::Changed
}

pub async fn update(
    state: &AppState,
    id: &str,
    input: EventInput,
    etag: Option<String>,
    scope: Scope,
    notify: bool,
) -> Result<Event, CalErr> {
    if !valid_id(id) {
        return Err(CalErr::Invalid("bad id".into()));
    }
    let w = writer(state).await?;
    let cfg = &state.cfg.calendar;
    let inst = cached_or_get(state, &w.src, &w.client, &w.tok, id).await?;
    let plan = if single(&inst, scope) {
        Plan {
            ops: vec![Op::Patch {
                id: id.to_string(),
                body: to_google(&input).map_err(inv)?,
            }],
            rollback: None,
        }
    } else {
        let (wall, m) = master_plan_inputs(&w, cfg, &inst).await?;
        recur::plan_update(scope, &inst, &wall, Some(&m), &input).map_err(inv)?
    };
    let res = match run(&w, &plan, id, etag.as_deref(), notify).await {
        Ok(r) => r.ok_or(CalErr::Internal)?,
        Err(e) if e.status == 412 => return Err(changed(state, &inst).await),
        Err(e) => {
            if e.reason == "rollback_failed" {
                // The series may be cut short at Google: drop the whole cache.
                let _ = invalidate(state, 0).await;
            }
            return Err(gerr(cfg, &w.src, e));
        }
    };
    let reshape = input.rrule.as_ref().is_some_and(|r| !r.is_empty());
    let ev = if single(&inst, scope) && !reshape {
        upsert(state, &res).await?
    } else {
        invalidate(
            state,
            if scope == Scope::Following && inst.recurring_id.is_some() && !reshape {
                inst.start_ts - 86_400
            } else {
                0
            },
        )
        .await?;
        let again = if scope == Scope::All && inst.recurring_id.is_some() {
            w.client.get(&w.tok, id).await.ok()
        } else {
            None
        };
        let r = again.as_ref().unwrap_or(&res);
        let mut ev = from_google(r).ok_or_else(|| CalErr::Google("bad_response".into()))?;
        ev.rrule = recurrence_of(r);
        ev
    };
    emit(state);
    Ok(ev)
}

pub async fn delete(
    state: &AppState,
    id: &str,
    etag: Option<String>,
    scope: Scope,
    notify: bool,
) -> Result<(), CalErr> {
    if !valid_id(id) {
        return Err(CalErr::Invalid("bad id".into()));
    }
    let w = writer(state).await?;
    let cfg = &state.cfg.calendar;
    let inst = cached_or_get(state, &w.src, &w.client, &w.tok, id).await?;
    let plan = if single(&inst, scope) {
        Plan {
            ops: vec![Op::Delete { id: id.to_string() }],
            rollback: None,
        }
    } else {
        let (wall, m) = master_plan_inputs(&w, cfg, &inst).await?;
        recur::plan_delete(scope, &inst, &wall, Some(&m)).map_err(inv)?
    };
    match run(&w, &plan, id, etag.as_deref(), notify).await {
        Ok(_) => {}
        Err(e) if e.status == 412 => return Err(changed(state, &inst).await),
        Err(e) => {
            if e.reason == "rollback_failed" {
                // The series may be cut short at Google: drop the whole cache.
                let _ = invalidate(state, 0).await;
            }
            return Err(gerr(cfg, &w.src, e));
        }
    }
    let i = id.to_string();
    state.db.call(move |c| dbc::event_delete(c, &i)).await?;
    if !single(&inst, scope) {
        invalidate(
            state,
            if scope == Scope::All {
                0
            } else {
                inst.start_ts - 86_400
            },
        )
        .await?;
    }
    emit(state);
    Ok(())
}

/// Answer an invitation (`accepted|declined|tentative`) on the instance or the whole series.
/// Google tells the organizer (`sendUpdates=all`; the answer is the point of the call).
pub async fn rsvp(state: &AppState, id: &str, answer: &str, scope: Scope) -> Result<Event, CalErr> {
    if !valid_id(id) {
        return Err(CalErr::Invalid("bad id".into()));
    }
    if !matches!(answer, "accepted" | "declined" | "tentative") || scope == Scope::Following {
        return Err(CalErr::Invalid("answer or scope".into()));
    }
    let w = writer(state).await?;
    let cfg = &state.cfg.calendar;
    let inst = cached_or_get(state, &w.src, &w.client, &w.tok, id).await?;
    let target = match (&inst.recurring_id, scope) {
        (Some(m), Scope::All) => m.clone(),
        _ => id.to_string(),
    };
    let ge = |e| gerr(cfg, &w.src, e);
    let raw = w.client.get(&w.tok, &target).await.map_err(ge)?;
    let mut list = raw["attendees"].as_array().cloned().unwrap_or_default();
    let mut found = false;
    for a in &mut list {
        if a["self"].as_bool() == Some(true) {
            a["responseStatus"] = json!(answer);
            found = true;
        }
    }
    if !found {
        return Err(CalErr::Invalid("not a guest".into()));
    }
    let res = w
        .client
        .patch(&w.tok, &target, &json!({"attendees": list}), None, true)
        .await
        .map_err(ge)?;
    let ev = if target == id {
        upsert(state, &res).await?
    } else {
        invalidate(state, 0).await?;
        let r = w.client.get(&w.tok, id).await.map_err(ge)?;
        from_google(&r).ok_or_else(|| CalErr::Google("bad_response".into()))?
    };
    emit(state);
    Ok(ev)
}

// ---- account ----

/// Seal `refresh` under the key in env `cfg.token_key_env` and store the account.
pub async fn put_account(
    state: &AppState,
    refresh: &Secret,
    scope: &str,
    email: &str,
    tz: &str,
) -> Result<(), CalErr> {
    let key = crate::config::resolve_secret(&state.cfg.calendar.token_key_env)
        .map_err(|_| CalErr::Internal)?;
    let (nonce, token) = super::seal::seal(&key, refresh.expose().as_bytes());
    let acct = dbc::Account {
        email: email.into(),
        token,
        nonce,
        scope: scope.into(),
        tz: tz.into(),
        connected_at: now_unix(),
    };
    state
        .db
        .call(move |c| {
            dbc::account_put(c, &acct)?;
            dbc::clear_cache(c)
        })
        .await?;
    super::forget_tokens();
    emit(state);
    Ok(())
}

/// Delete the account and the cache; returns the refresh token (to revoke), if it opens.
pub async fn drop_account(state: &AppState) -> Result<Option<Secret>, CalErr> {
    let (src, _) = load_source(state).await;
    state
        .db
        .call(|c| {
            dbc::account_delete(c)?;
            dbc::clear_cache(c)
        })
        .await?;
    super::forget_tokens();
    emit(state);
    Ok(match src {
        Source::Connected { refresh, .. } => Some(refresh),
        _ => None,
    })
}

async fn post_form(cfg: &CalendarConfig, url: &str, body: String) -> Result<(u16, Value), ()> {
    let c = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|_| ())?;
    let r = c
        .post(url)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|_| ())?;
    let _ = cfg;
    let status = r.status().as_u16();
    Ok((status, r.json().await.unwrap_or(Value::Null)))
}

/// The authorization-code exchange: `(refresh_token, granted scope)`; errors carry nothing.
pub async fn exchange_code(
    cfg: &CalendarConfig,
    client: (&str, &str),
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<(Secret, String), CalErr> {
    let body = format!(
        "client_id={}&client_secret={}&code={}&code_verifier={}&redirect_uri={}&grant_type=authorization_code",
        urlencode(client.0),
        urlencode(client.1),
        urlencode(code),
        urlencode(verifier),
        urlencode(redirect_uri)
    );
    let (status, v) = post_form(cfg, &cfg.token_url, body)
        .await
        .map_err(|()| CalErr::Google("network".into()))?;
    if status != 200 {
        return Err(CalErr::Google("token".into()));
    }
    let refresh = v["refresh_token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .ok_or_else(|| CalErr::Google("no_refresh_token".into()))?;
    Ok((
        Secret::new(refresh),
        v["scope"].as_str().unwrap_or("").to_string(),
    ))
}

/// Revoke a token at Google; failures are ignored by the caller.
pub async fn revoke(cfg: &CalendarConfig, token: &Secret) {
    let body = format!("token={}", urlencode(token.expose()));
    let _ = post_form(cfg, &cfg.revoke_url, body).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_utc_months_padded_by_a_day() {
        // 2026-12-01 .. 2027-01-01
        let w = windows(1_796_083_200, 1_798_761_600);
        assert_eq!(w, vec![(1_796_083_200 - 86_400, 1_798_761_600 + 86_400)]);
        // Crossing a month and a year.
        let w = windows(1_798_675_200, 1_798_848_000);
        assert_eq!(w.len(), 2);
        assert_eq!(w[1].0, 1_798_761_600 - 86_400);
    }
}
