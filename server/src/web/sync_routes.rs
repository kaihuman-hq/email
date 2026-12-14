//! "Sync problems" (v20 WP-B): Gmail changes refused 5 times (`imap_queue` rows parked).
//! `GET /sync/problems` lists them (HTML pane page, or JSON with `Accept: application/json`);
//! `POST /sync/problems` (`id` = row id or `all`, `action` = `retry` | `drop`) retries or
//! drops them and answers with the updated page. API: `docs/workflow-api.md`, "Sync problems".

use axum::extract::{Form, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use maud::{Markup, html};
use serde::{Deserialize, Serialize};

use super::AppState;
use super::error::{AppError, AppResult};
use super::templates::{back_button, empty_state, time_el};
use super::workflow_routes::{changed, reply};
use crate::db::imap_queue::{self, Op};
use crate::db::{now_unix, threads};
use crate::imap::ImapCommand;

pub fn router() -> Router<AppState> {
    Router::new().route("/sync/problems", get(list).post(act))
}

/// One parked change, as shown and as JSON.
#[derive(Debug, Clone, Serialize)]
pub struct Problem {
    pub id: i64,
    pub gm_thrid: Option<i64>,
    /// Thread subject when the change belongs to one stored thread.
    pub subject: Option<String>,
    /// `labels` or `flags`.
    pub kind: &'static str,
    pub uids: usize,
    pub add: Vec<String>,
    pub remove: Vec<String>,
    pub tries: i64,
    pub last_error: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Serialize)]
pub struct Problems {
    pub count: usize,
    /// Rows still waiting to be sent (parked ones included).
    pub queued: i64,
    pub problems: Vec<Problem>,
}

pub(crate) async fn load(s: &AppState) -> AppResult<Problems> {
    Ok(s.db
        .call(|c| {
            let rows = imap_queue::parked(c)?;
            let mut problems = Vec::with_capacity(rows.len());
            for r in rows {
                let subject = match r.gm_thrid {
                    Some(t) => threads::get_thread(c, t)?.map(|t| t.subject),
                    None => None,
                };
                let (kind, uids, add, remove) = match r.op {
                    Op::Labels { uids, add, remove } => ("labels", uids, add, remove),
                    Op::Flags { uids, add, remove } => ("flags", uids, add, remove),
                };
                problems.push(Problem {
                    id: r.id,
                    gm_thrid: r.gm_thrid,
                    subject,
                    kind,
                    uids: uids.len(),
                    add,
                    remove,
                    tries: r.tries,
                    last_error: r.last_error,
                    created_at: r.created_at,
                });
            }
            Ok(Problems {
                count: problems.len(),
                queued: imap_queue::count(c)?,
                problems,
            })
        })
        .await?)
}

async fn list(State(s): State<AppState>, h: HeaderMap) -> AppResult<Response> {
    let p = load(&s).await?;
    Ok(reply(&h, &p, |p| page(p, now_unix())))
}

#[derive(Debug, Deserialize)]
pub struct ActForm {
    /// Row id, or `all`.
    pub id: String,
    /// `retry` or `drop`.
    pub action: String,
}

/// Retry or drop one parked change (`Some(id)`, 404 when unknown) or all of them (`None`).
pub(crate) async fn act_core(s: &AppState, ids: Option<i64>, retry: bool) -> AppResult<()> {
    let hit =
        s.db.call(move |c| {
            let targets: Vec<i64> = match ids {
                Some(id) => vec![id],
                None => imap_queue::parked(c)?.into_iter().map(|r| r.id).collect(),
            };
            let mut n = 0;
            for id in targets {
                let ok = if retry {
                    imap_queue::retry(c, id)?
                } else {
                    imap_queue::drop_row(c, id)?
                };
                n += usize::from(ok);
            }
            Ok(n)
        })
        .await?;
    if ids.is_some() && hit == 0 {
        return Err(AppError::not_found("no such sync problem"));
    }
    if retry {
        // A full channel is fine: the worker reads the table on its next pass.
        let _ = s.imap_tx.try_send(ImapCommand::Wake);
    }
    Ok(())
}

async fn act(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<ActForm>,
) -> AppResult<Response> {
    let ids: Option<i64> = match f.id.trim() {
        "all" => None,
        n => Some(n.parse().map_err(|_| AppError::bad("bad id"))?),
    };
    let retry = match f.action.as_str() {
        "retry" => true,
        "drop" => false,
        a => return Err(AppError::bad(format!("bad action `{a}`"))),
    };
    act_core(&s, ids, retry).await?;
    let p = load(&s).await?;
    if super::workflow_routes::wants_json(&h) {
        let mut r = axum::response::IntoResponse::into_response(Json(&p));
        r.headers_mut().insert(
            "hx-trigger",
            axum::http::HeaderValue::from_static("mail-changed"),
        );
        return Ok(r);
    }
    Ok(changed(&h, &p, |p| page(p, now_unix())))
}

fn change_line(p: &Problem) -> Markup {
    html! {
        span.sync-change {
            @for l in &p.add { span.sync-op.add { "+" (l) } " " }
            @for l in &p.remove { span.sync-op.rm { "−" (l) } " " }
            span.muted { "· " (p.uids) (if p.uids == 1 { " message" } else { " messages" }) }
        }
    }
}

/// The pane page.
pub fn page(p: &Problems, now: i64) -> Markup {
    html! {
        section #sync-problems.pane-page {
            header.pane-head {
                (back_button())
                div.pane-title {
                    h1 { "Sync problems" }
                    p.muted {
                        "Changes Gmail refused five times. They are kept here: Retry sends one again, "
                        "Drop forgets it (your change stays in this app, Gmail keeps its old labels)."
                    }
                }
                @if p.count > 1 {
                    span.sync-all {
                        button.btn.btn-sm type="button" hx-post="/sync/problems"
                            hx-vals=r#"{"id":"all","action":"retry"}"# hx-target="#pane" { "Retry all" }
                        button.btn.btn-sm.btn-ghost type="button" hx-post="/sync/problems"
                            hx-vals=r#"{"id":"all","action":"drop"}"# hx-target="#pane" { "Drop all" }
                    }
                }
            }
            @if p.problems.is_empty() {
                (empty_state("check", "No sync problems", "Every change reached Gmail."))
            } @else {
                ul.sync-list {
                    @for r in &p.problems {
                        li.sync-row data-id=(r.id) data-thread=[r.gm_thrid] {
                            div.sync-main {
                                @match (&r.subject, r.gm_thrid) {
                                    (Some(subj), Some(t)) => a.sync-subject href={"#thread-" (t)}
                                        hx-get={"/threads/" (t)} hx-target="#pane" {
                                        (if subj.is_empty() { "(no subject)" } else { subj.as_str() })
                                    },
                                    _ => span.sync-subject {
                                        (if r.kind == "flags" { "Read / unread change" } else { "Label change" })
                                    },
                                }
                                (change_line(r))
                                @if let Some(e) = &r.last_error {
                                    code.sync-err title=(e) { (e) }
                                }
                            }
                            span.sync-when { (time_el(r.created_at, now)) }
                            span.sync-actions {
                                button.btn.btn-sm type="button" hx-post="/sync/problems"
                                    hx-vals={r#"{"id":""# (r.id) r#"","action":"retry"}"#} hx-target="#pane" { "Retry" }
                                button.btn.btn-sm.btn-ghost type="button" hx-post="/sync/problems"
                                    hx-vals={r#"{"id":""# (r.id) r#"","action":"drop"}"#} hx-target="#pane" { "Drop" }
                            }
                        }
                    }
                }
            }
        }
    }
}
