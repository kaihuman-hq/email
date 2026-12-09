//! Settings page (`GET /settings`), prefs API (`GET /prefs.json`, `POST /settings`). v20 WP-E:
//! the server copy of the prefs is the truth; `web/src/settings.ts` mirrors it to localStorage
//! (`pref:<name>`) so readers stay synchronous. See `docs/workflow-api.md`, "Settings".

use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use maud::{Markup, html};
use serde_json::{Map, Value};

use super::AppState;
use super::error::{AppError, AppResult};
use crate::db::prefs::{self, Prefs};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/settings", get(page).post(save))
        .route("/prefs.json", get(json))
}

async fn json(State(s): State<AppState>) -> AppResult<impl IntoResponse> {
    let p = s.db.call(|c| prefs::load(c)).await?;
    Ok(Json(p))
}

async fn save(
    State(s): State<AppState>,
    Json(body): Json<Map<String, Value>>,
) -> AppResult<impl IntoResponse> {
    prefs::validate(&body).map_err(AppError::bad)?;
    let p =
        s.db.call(move |c| Ok(prefs::update(c, &body)))
            .await?
            .map_err(AppError::bad)?;
    Ok(Json(p))
}

async fn page(State(s): State<AppState>) -> AppResult<Markup> {
    let p = s.db.call(|c| prefs::load(c)).await?;
    Ok(view(&p))
}

/// (name, label, help, [(value, label)])
type Field = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

const FIELDS: &[Field] = &[
    (
        "advance",
        "After Done or Delete in the reader",
        "Which conversation opens next.",
        &[
            ("next", "The next one"),
            ("previous", "The previous one"),
            ("list", "Back to the list"),
        ],
    ),
    (
        "zoom",
        "Interface size",
        "Auto follows the window width.",
        &[
            ("auto", "Auto"),
            ("1", "100%"),
            ("1.15", "115%"),
            ("1.34", "134%"),
            ("1.66", "166%"),
        ],
    ),
    (
        "start",
        "Start view",
        "Opened when you load the app without a #view.",
        &[
            ("needs-answer", "Needs answer"),
            ("overview", "Overview"),
            ("today", "Today"),
            ("zen", "Zen"),
        ],
    ),
    (
        "keys",
        "Single-letter shortcuts",
        "Off keeps Ctrl/⌘ shortcuts (K for the palette, Enter to send).",
        &[("on", "On"), ("off", "Off")],
    ),
    (
        "preview",
        "Preview pane",
        "Show the open conversation beside the list on wide screens.",
        &[("off", "Off"), ("on", "On")],
    ),
    (
        "theme",
        "Theme",
        "Auto follows the system.",
        &[("auto", "Auto"), ("light", "Light"), ("dark", "Dark")],
    ),
    (
        "after_send",
        "After sending a reply",
        "Where the conversation goes when the reply is sent (Undo puts it back).",
        &[("done", "Done"), ("waiting", "Waiting"), ("stay", "Stay")],
    ),
];

fn value<'a>(p: &'a Prefs, name: &str) -> &'a str {
    match name {
        "advance" => &p.advance,
        "zoom" => &p.zoom,
        "start" => &p.start,
        "keys" => &p.keys,
        "preview" => &p.preview,
        "after_send" => &p.after_send,
        _ => &p.theme,
    }
}

pub fn view(p: &Prefs) -> Markup {
    html! {
        section #settings.pane-page data-island="settings" {
            header.pane-head {
                div.pane-title {
                    h1 { "Settings" }
                    p.muted { "Kept on the server: the same in every browser." }
                }
            }
            // No inline handler (CSP `script-src 'self'`, v23 C7): selects alone never submit a
            // form, and `settings.ts` saves each change.
            form.settings-form {
                @for (name, label, help, opts) in FIELDS {
                    @let cur = value(p, name);
                    div.set-row data-pref-row=(name) {
                        label.set-label for={"pref-" (name)} {
                            strong { (label) }
                            span.muted.small { (help) }
                        }
                        select.set-input id={"pref-" (name)} data-pref=(name) {
                            @for (v, l) in *opts {
                                option value=(v) selected[*v == cur] { (l) }
                            }
                        }
                    }
                }
            }
        }
    }
}
