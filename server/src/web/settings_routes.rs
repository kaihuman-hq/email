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
use crate::keymap;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/settings", get(page).post(save))
        .route("/prefs.json", get(json))
}

pub(crate) async fn json(State(s): State<AppState>) -> AppResult<impl IntoResponse> {
    let p = s.db.call(|c| prefs::load(c)).await?;
    Ok(Json(p))
}

/// Validate and merge a partial prefs update (shared with `/api/v1`).
pub(crate) async fn save_core(s: &AppState, body: Map<String, Value>) -> AppResult<Prefs> {
    prefs::validate(&body).map_err(AppError::bad)?;
    s.db.call(move |c| Ok(prefs::update(c, &body)))
        .await?
        .map_err(AppError::bad)
}

async fn save(
    State(s): State<AppState>,
    Json(body): Json<Map<String, Value>>,
) -> AppResult<impl IntoResponse> {
    Ok(Json(save_core(&s, body).await?))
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
        "Default keeps one size at every window width; browser zoom also works.",
        &[
            ("auto", "Default (100%)"),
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
            ("home", "Home"),
            ("today", "Today"),
            ("sweep", "Sweep"),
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
    (
        "feed_expire_days",
        "Feed: unread mail goes to Done after",
        "Nothing is deleted. Not for flagged, set-aside, To do or project mail.",
        &[
            ("0", "Never"),
            ("3", "3 days"),
            ("7", "7 days"),
            ("14", "14 days"),
            ("30", "30 days"),
        ],
    ),
    (
        "records_expire_days",
        "Records: unread mail goes to Done after",
        "Nothing is deleted. Not for flagged, set-aside, To do or project mail.",
        &[
            ("0", "Never"),
            ("7", "7 days"),
            ("14", "14 days"),
            ("30", "30 days"),
            ("60", "60 days"),
            ("90", "90 days"),
        ],
    ),
    (
        "sweep_at",
        "Daily Sweep reminder",
        "A notification at this local time when Sweep has 3 or more batches.",
        &[
            ("off", "Off"),
            ("06:00", "06:00"),
            ("07:00", "07:00"),
            ("08:00", "08:00"),
            ("09:00", "09:00"),
            ("10:00", "10:00"),
            ("11:00", "11:00"),
            ("12:00", "12:00"),
            ("13:00", "13:00"),
            ("14:00", "14:00"),
            ("15:00", "15:00"),
            ("16:00", "16:00"),
            ("17:00", "17:00"),
            ("18:00", "18:00"),
            ("19:00", "19:00"),
            ("20:00", "20:00"),
            ("21:00", "21:00"),
            ("22:00", "22:00"),
        ],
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
        "feed_expire_days" => &p.feed_expire_days,
        "records_expire_days" => &p.records_expire_days,
        "sweep_at" => &p.sweep_at,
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
            (keyboard(p))
        }
    }
}

/// "Keyboard" section: one input per remappable key (single characters only). Save / Reset are
/// handled by `settings.ts`; the server validates (`keymap::validate`) and the message shows here.
fn keyboard(p: &Prefs) -> Markup {
    html! {
        section.set-keys data-keymap {
            h2 { "Keyboard" }
            p.muted.small {
                "Move a single-key shortcut to another key: one character each, not g, f or * "
                "(they start sequences) and not a key another action uses. The old key then does "
                "nothing. Calendar, calendar dialog, sender categories, composer (Ctrl/⌘ Shift + letter) and "
                "filter (f then …) keys are moved among their own kind, so one key may be used in each. "
                "Keys for reading a thread must also differ from the list keys."
            }
            @for r in keymap::rows().iter().filter(|r| r.remap) {
                @let def = r.keys.split(" / ").next().and_then(|a| a.rsplit(' ').next()).unwrap_or("");
                @let def = if keymap::ns(r) == "compose" || r.keys.starts_with("f ") { def.to_lowercase() } else { def.to_string() };
                @let def = def.as_str();
                div.set-row {
                    label.set-label for={"key-" (r.id)} {
                        strong { (r.label) }
                        @if r.when == "calendar" { " " span.muted.small { "(calendar)" } }
                        @else if keymap::ns(r) == "reader" { " " span.muted.small { "(reading a thread)" } }
                        @else if keymap::ns(r) == "categories" { " " span.muted.small { "(sender categories)" } }
                        @else if keymap::ns(r) == "cal-dialog" { " " span.muted.small { "(calendar dialogs)" } }
                        @else if keymap::ns(r) == "sweep" { " " span.muted.small { "(Sweep)" } }
                        @else if r.when == "compose" { " " span.muted.small { "(composer, Ctrl/⌘ Shift)" } }
                        @else if r.keys.starts_with("f ") { " " span.muted.small { "(f then …)" } }
                    }
                    input.set-input id={"key-" (r.id)} data-key-id=(r.id) data-default=(def)
                        value=(p.keymap.get(&r.id).map_or(def, String::as_str))
                        maxlength="1" size="2" autocomplete="off" spellcheck="false";
                }
            }
            div.set-row {
                button.btn.btn-primary type="button" data-keymap-save { "Save keys" }
                button.btn type="button" data-keymap-reset { "Reset keys" }
                span.muted.small data-keymap-msg role="status" {}
            }
        }
    }
}
