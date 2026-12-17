//! Rule suggestions on the desktop (zero plan F2, WP-D): `GET /suggestions` (fragment at the head
//! of the Rules page), `POST /suggestions/accept|dismiss` (JSON), and [`trigger`], the
//! `HX-Trigger: {"suggest": ...}` header a Done / Move / Delete answers with when the action
//! crossed a bar. Scoring and saving: `zero::suggest`. Browser: `web/src/suggest-toast.ts`.

use axum::extract::State;
use axum::http::HeaderValue;
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use maud::{Markup, html};
use serde::Deserialize;
use serde_json::{Value, json};

use super::AppState;
use super::error::{AppError, AppResult};
use super::routes::my_addrs;
use crate::db::now_unix;
use crate::zero::suggest::{self, AcceptIn, Suggestion};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/suggestions", get(list))
        .route("/suggestions/accept", post(accept))
        .route("/suggestions/dismiss", post(dismiss))
}

/// `HX-Trigger` value for an action on `gm_thrid`: `mail-changed`, plus `suggest` when the action
/// crossed a bar. Never fails the action: a scoring error just leaves the suggestion out.
pub(crate) async fn trigger(s: &AppState, gm_thrid: i64) -> HeaderValue {
    let sug = suggest::after(s, gm_thrid).await.ok().flatten();
    trigger_value(sug.as_ref())
}

/// [`trigger`] for one act over several threads (stack move / delete, whole-view bulk).
pub(crate) async fn trigger_many(s: &AppState, ids: Vec<i64>) -> HeaderValue {
    let sug = suggest::after_many(s, ids).await.ok().flatten();
    trigger_value(sug.as_ref())
}

pub(crate) fn trigger_value(sug: Option<&Suggestion>) -> HeaderValue {
    match sug {
        None => HeaderValue::from_static("mail-changed"),
        Some(sg) => {
            let v = json!({ "mail-changed": null, "suggest": sg });
            HeaderValue::from_str(&v.to_string())
                .unwrap_or_else(|_| HeaderValue::from_static("mail-changed"))
        }
    }
}

fn act_label(a: &suggest::SuggestAction) -> String {
    match a.id.as_str() {
        "delete" => "Always delete".into(),
        "delete_after" => format!("Delete after {} days", a.days.unwrap_or(7)),
        "archive" => "Skip the inbox".into(),
        "move" => match a.to.as_deref() {
            Some("records" | "paper-trail") => "Send to Records".into(),
            Some("feed") => "Send to Feed".into(),
            Some(t) => format!("Send to {t}"),
            None => "Move".into(),
        },
        other => other.into(),
    }
}

/// The suggestion list at the head of the Rules page (empty when there is none).
pub fn list_markup(items: &[Suggestion]) -> Markup {
    html! {
        @if !items.is_empty() {
            section.suggest-list aria-label="Suggested rules" {
                h2 { "Suggested rules" }
                ul {
                    @for sg in items {
                        li.suggest-item data-key=(sg.key) {
                            span.suggest-text { (sg.text) }
                            span.muted.small { (sg.evidence.n) " in " (sg.evidence.days) " days · " (sg.evidence.unopened) " unopened" }
                            span.suggest-acts {
                                @for (i, a) in sg.actions.iter().enumerate() {
                                    button type="button" class=(if i == 0 { "btn btn-sm sg-yes" } else { "btn btn-sm btn-ghost" })
                                        data-sg-accept=(a.id) data-days=[a.days] data-to=[a.to.as_deref()] {
                                        (act_label(a))
                                    }
                                }
                                button.btn.btn-sm.btn-ghost type="button" data-sg-dismiss { "Not now" }
                            }
                        }
                    }
                }
            }
        }
    }
}

async fn list(State(s): State<AppState>) -> AppResult<Markup> {
    let me = my_addrs(&s);
    let l =
        s.db.call(move |c| suggest::list(c, now_unix(), &me))
            .await?;
    Ok(list_markup(&l.items))
}

#[derive(Deserialize)]
struct AcceptForm {
    key: String,
    action: String,
    #[serde(default)]
    days: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    apply: Option<String>,
}

async fn accept(State(s): State<AppState>, Form(f): Form<AcceptForm>) -> AppResult<Json<Value>> {
    let days = match f.days.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(d) => Some(d.parse::<i64>().map_err(|e| AppError::bad(e.to_string()))?),
    };
    let a = AcceptIn {
        key: f.key,
        action: f.action,
        days,
        to: f.to.filter(|t| !t.trim().is_empty()),
        apply: matches!(f.apply.as_deref(), Some("1" | "true" | "on")),
    };
    let out = suggest::accept(&s, &a).await?;
    Ok(Json(
        json!({ "rule_id": out.rule_id, "applied": out.applied }),
    ))
}

#[derive(Deserialize)]
struct DismissForm {
    key: String,
}

async fn dismiss(State(s): State<AppState>, Form(f): Form<DismissForm>) -> AppResult<Json<Value>> {
    let until = suggest::dismiss(&s, &f.key).await?;
    Ok(Json(json!({ "until": until })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zero::suggest::{Evidence, SuggestAction};

    #[test]
    fn trigger_carries_mail_changed_and_the_suggestion() {
        assert_eq!(trigger_value(None), "mail-changed");
        let sg = Suggestion {
            key: "from:a@x.example".into(),
            text: "Always delete?".into(),
            evidence: Evidence {
                n: 5,
                unopened: 4,
                days: 14,
            },
            actions: vec![SuggestAction {
                id: "delete".into(),
                days: None,
                to: None,
            }],
        };
        let v: Value = serde_json::from_str(trigger_value(Some(&sg)).to_str().unwrap()).unwrap();
        assert!(v.get("mail-changed").is_some());
        assert_eq!(v["suggest"]["key"], "from:a@x.example");
        assert_eq!(v["suggest"]["actions"][0]["id"], "delete");
    }
}
