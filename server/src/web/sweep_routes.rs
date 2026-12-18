//! Sweep (zero plan F1, WP-D): `GET /sweep` page into `#list`, `POST /sweep/act` (JSON answer),
//! `POST /sweep/undo`, `POST /sweep/setup`. Batches come from `zero::sweep::batches`, the same
//! function as `GET /api/v1/sweep`. Markup: `sweep_templates.rs`; browser: `web/src/sweep.ts`.

use axum::extract::State;
use axum::http::HeaderValue;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use maud::Markup;
use serde::Deserialize;
use serde_json::{Value, json};

use super::AppState;
use super::error::{AppError, AppResult};
use super::routes::my_addrs;
use super::sweep_templates as tpl;
use crate::db::{DbResult, now_unix, threads};
use crate::zero::sweep::{self, Action, Sample, SetupIn, Sweep, SweepAct};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/sweep", get(view))
        .route("/sweep/act", post(act))
        .route("/sweep/undo", post(undo))
        .route("/sweep/setup", post(setup))
}

/// Rows shown when a batch is opened (Space): at most this many per batch.
const ROWS: usize = 50;

fn rows_of(c: &rusqlite::Connection, sw: &Sweep) -> DbResult<Vec<Vec<Sample>>> {
    let mut out = Vec::with_capacity(sw.batches.len());
    for b in &sw.batches {
        let mut rs = Vec::new();
        for id in b.ids.iter().take(ROWS) {
            let Ok(n) = id.parse::<i64>() else { continue };
            if let Some(t) = threads::get_thread(c, n)? {
                rs.push(Sample {
                    id: id.clone(),
                    subject: t.subject,
                    at: t.last_message_at,
                });
            }
        }
        out.push(rs);
    }
    Ok(out)
}

pub(crate) async fn load(s: &AppState) -> AppResult<(Sweep, Vec<Vec<Sample>>)> {
    let me = my_addrs(s);
    Ok(s.db
        .call(move |c| {
            let sw = sweep::batches(c, now_unix(), &me)?;
            let rows = rows_of(c, &sw)?;
            Ok((sw, rows))
        })
        .await?)
}

async fn view(State(s): State<AppState>) -> AppResult<Markup> {
    let (sw, rows) = load(&s).await?;
    Ok(tpl::page(&sw, &rows, now_unix()))
}

/// Form of `POST /sweep/act`: the fields of op `sweep`, ids comma separated, rule `1` / `0`.
#[derive(Deserialize)]
struct ActForm {
    batch: String,
    #[serde(default)]
    ids: String,
    action: String,
    #[serde(default)]
    days: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    until: Option<String>,
    #[serde(default)]
    rule: Option<String>,
}

fn num(v: &Option<String>) -> AppResult<Option<i64>> {
    match v.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(x) => x
            .parse()
            .map(Some)
            .map_err(|e: std::num::ParseIntError| AppError::bad(e.to_string())),
    }
}

fn parse_act(f: &ActForm) -> AppResult<SweepAct> {
    let action: Action = serde_json::from_value(Value::String(f.action.trim().into()))
        .map_err(|_| AppError::bad(format!("unknown action {}", f.action)))?;
    Ok(SweepAct {
        batch: f.batch.clone(),
        ids: f
            .ids
            .split(',')
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .map(String::from)
            .collect(),
        action,
        days: num(&f.days)?,
        to: f.to.clone().filter(|t| !t.trim().is_empty()),
        until: num(&f.until)?,
        rule: matches!(f.rule.as_deref(), Some("1" | "true" | "on")),
    })
}

fn mail_changed(mut r: Response) -> Response {
    r.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    r
}

/// `POST /sweep/act`: JSON `{ok, done, rule_id?, unsub_failed?, undo}` (`undo` goes back to `/sweep/undo` as is).
async fn act(State(s): State<AppState>, Form(f): Form<ActForm>) -> AppResult<Response> {
    let a = parse_act(&f)?;
    let me = my_addrs(&s);
    let (done, undo) = crate::zero::sweep::act(&s, &a, &me).await?;
    let mut out = json!({ "ok": true, "done": done.done, "undo": undo });
    if let Some(id) = done.rule_id {
        out["rule_id"] = json!(id);
    }
    if done.unsub_failed {
        out["unsub_failed"] = json!(true);
    }
    Ok(mail_changed(Json(out).into_response()))
}

#[derive(Deserialize)]
struct UndoForm {
    undo: String,
}

/// `POST /sweep/undo`: the `undo` value of an act answer (JSON text).
async fn undo(State(s): State<AppState>, Form(f): Form<UndoForm>) -> AppResult<Response> {
    let v: Value = serde_json::from_str(&f.undo).map_err(|e| AppError::bad(e.to_string()))?;
    crate::zero::sweep::undo(&s, &v).await?;
    Ok(mail_changed(Json(json!({ "ok": true })).into_response()))
}

/// `POST /sweep/setup` (form of the setup card): writes the rules, then answers the page again.
/// `skip=1` ("Not now") sends an empty setup, so the card is not offered again.
async fn setup(
    State(s): State<AppState>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Markup> {
    let mut i = SetupIn::default();
    let mut skip = false;
    for (k, v) in pairs {
        match k.as_str() {
            "notice_rules" => i.notice_rules.push(v),
            "feed_expire_days" => i.feed_expire_days = v.parse().ok(),
            "records_expire_days" => i.records_expire_days = v.parse().ok(),
            "skip" => skip = v == "1",
            _ => {}
        }
    }
    if skip {
        i = SetupIn {
            feed_expire_days: Some(0),
            records_expire_days: Some(0),
            ..SetupIn::default()
        };
    }
    crate::zero::sweep::setup(&s, &i).await?;
    view(State(s)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn act_form_parses_into_the_op() {
        let f = ActForm {
            batch: "notice:from:x".into(),
            ids: "1, 2,".into(),
            action: "delete_after".into(),
            days: Some("7".into()),
            to: Some(String::new()),
            until: None,
            rule: Some("1".into()),
        };
        let a = parse_act(&f).unwrap();
        assert_eq!(a.ids, vec!["1", "2"]);
        assert_eq!(a.action, Action::DeleteAfter);
        assert_eq!((a.days, a.to, a.rule), (Some(7), None, true));
        let bad = ActForm {
            action: "nuke".into(),
            ..f
        };
        assert!(parse_act(&bad).is_err());
    }
}
