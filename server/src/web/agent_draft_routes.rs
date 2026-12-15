//! Owner side of agent drafts (agent API plan, WP-C "Owner UI"). An agent can only write a draft
//! and flag "send requested"; the owner opens it in the composer (`GET /compose?draft=agent:..`),
//! sees who wrote it and which recipients they never wrote to, and sends it like any mail.
//! The first-contact tick is enforced here, not in the browser: [`check_send`] runs at the top of
//! `POST /send` and recomputes the recipients from what is actually being sent.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use maud::{Markup, html};
use serde_json::Value;

use super::AppState;
use super::error::{AppError, AppResult};
use crate::db::agent_owner;

pub fn router() -> Router<AppState> {
    Router::new().route("/agent-drafts", get(list))
}

/// What the composer shows for an agent draft.
#[derive(Debug, Clone)]
pub struct AgentInit {
    pub key: String,
    pub client: String,
    pub requested: bool,
    /// Recipients (To, Cc) the owner never sent to.
    pub first: Vec<String>,
    /// All recipients (To, Cc), for the "known" list.
    pub all: Vec<String>,
}

/// An agent draft ready for the composer.
pub struct Opened {
    pub init: AgentInit,
    pub to: String,
    pub cc: String,
    pub subject: String,
    pub from: String,
    pub thread: Option<i64>,
    pub body: String,
}

/// Bare lowercase addresses of a recipient field.
pub fn addrs(field: &str) -> Vec<String> {
    field
        .split([',', ';', '\n'])
        .filter_map(|p| crate::db::contacts::parse_addr(p).map(|(_, a)| a))
        .collect()
}

fn own(s: &AppState) -> Vec<String> {
    s.cfg.identities.iter().map(|i| i.email.clone()).collect()
}

/// `agent:<grant>:<n>` shape only (a cheap check before the lookup).
pub fn is_agent_key(k: &str) -> bool {
    k.starts_with("agent:") && crate::db::drafts::valid_key(k)
}

/// The draft behind `key` while it is still an agent draft; `None` when gone or adopted.
pub async fn open(s: &AppState, key: &str) -> AppResult<Option<Opened>> {
    if !is_agent_key(key) {
        return Ok(None);
    }
    let (k, me) = (key.to_string(), own(s));
    let r =
        s.db.call(move |c| {
            let Some(d) = agent_owner::get(c, &k)? else {
                return Ok(None);
            };
            let f: Value = serde_json::from_str(&d.fields).unwrap_or_default();
            let text = |n: &str| f[n].as_str().unwrap_or_default().to_string();
            let mut all = addrs(&text("to"));
            all.extend(addrs(&text("cc")));
            let first = agent_owner::first_contacts(c, &me, &all)?;
            Ok(Some((d, f, first, all)))
        })
        .await?;
    Ok(r.map(|(d, f, first, all)| {
        let text = |n: &str| f[n].as_str().unwrap_or_default().to_string();
        Opened {
            to: text("to"),
            cc: text("cc"),
            subject: text("subject"),
            from: text("from"),
            thread: text("thread").parse().ok(),
            body: d.body.clone(),
            init: AgentInit {
                key: d.key,
                client: d.client,
                requested: d.send_requested_at.is_some(),
                first,
                all,
            },
        }
    }))
}

/// Pre-step of `POST /send`: with an `agent_draft` field, every recipient (To, Cc, Bcc) the
/// owner never sent to must be named in `ack` (comma-separated addresses). Recomputed from the
/// recipients being sent, never from what the form claims. Refused = nothing is stored.
pub async fn check_send(
    s: &AppState,
    agent_draft: &str,
    ack: &str,
    recipients: &[String],
) -> AppResult<()> {
    if agent_draft.is_empty() {
        return Ok(());
    }
    if !is_agent_key(agent_draft) {
        return Err(AppError::bad("invalid agent draft"));
    }
    let (me, rcpt) = (own(s), recipients.to_vec());
    let first =
        s.db.call(move |c| agent_owner::first_contacts(c, &me, &rcpt))
            .await?;
    let ticked = addrs(ack);
    let missing: Vec<&String> = first.iter().filter(|a| !ticked.contains(a)).collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(AppError(
        StatusCode::UNPROCESSABLE_ENTITY,
        format!(
            "You never wrote to {}. Tick \"I know this recipient\" for each address first.",
            missing
                .iter()
                .map(|a| a.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    ))
}

/// Banner and first-contact ticks at the top of the composer sheet.
pub fn banner(a: &AgentInit) -> Markup {
    html! {
        div.agent-banner data-island="compose-extra" role="note" {
            input type="hidden" name="agent_draft" value=(a.key);
            input type="hidden" name="ack" value="" data-agent-ack;
            p.agent-who {
                "Written by " strong { (a.client) }
                @if a.requested { " · send requested" }
            }
            p.muted.small { "Nothing leaves until you press Send. Check the recipients and the text." }
            @if !a.first.is_empty() {
                ul.agent-first aria-label="Recipients you never wrote to" {
                    @for addr in &a.first {
                        li { label {
                            input type="checkbox" data-agent-tick value=(addr);
                            " " span.chip.chip-first { "First contact" } " " (addr) " · I know this recipient"
                        } }
                    }
                }
            }
        }
    }
}

async fn list(State(s): State<AppState>) -> AppResult<Markup> {
    let rows =
        s.db.call(|c| crate::db::drafts::list_new(c))
            .await?
            .into_iter()
            .filter(|d| d.origin == "agent")
            .collect::<Vec<_>>();
    Ok(html! {
        article.pane-page.agent-drafts {
            header.pane-head { div.pane-title { h1 { "Agent drafts" } } }
            div.sheet {
                @if rows.is_empty() {
                    p.muted { "No agent drafts." }
                }
                ul.agent-list {
                    @for d in &rows {
                        li {
                            a href="#" hx-get={"/compose?draft=" (d.key)} hx-target="#pane" {
                                span.chip.chip-agent { "Agent draft · " (d.client) }
                                " " (if d.subject.trim().is_empty() { "(no subject)" } else { d.subject.trim() })
                            }
                            span.muted.small { " to " (d.to) }
                        }
                    }
                }
            }
        }
    })
}
