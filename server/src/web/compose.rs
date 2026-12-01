//! Compose/reply form, `POST /send` (outbox, undo) and `DELETE /outbox/:id`.

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use maud::Markup;
use serde::Deserialize;

use super::error::{AppError, AppResult};
use super::{AppState, templates};
use crate::db::threads::{self, MessageRow};
use crate::db::{contacts, thread_state};
use crate::db::{now_unix, outbox};
use crate::sender::{OutgoingEmail, generate_message_id, render_markdown};

/// Identity (as `From`) matching the address the thread's latest message was
/// sent to; falls back to the default identity.
pub fn reply_identity(s: &AppState, msgs: &[MessageRow]) -> String {
    msgs.iter()
        .rev()
        .flat_map(|m| m.to_addrs.iter().chain(&m.cc_addrs))
        .find_map(|a| s.cfg.identity(&bare_addr(a)).map(|i| i.email.clone()))
        .or_else(|| s.cfg.default_identity().map(|i| i.email.clone()))
        .unwrap_or_default()
}

/// `Name <a@b>` → `a@b`.
fn bare_addr(a: &str) -> String {
    match (a.rfind('<'), a.rfind('>')) {
        (Some(l), Some(r)) if l < r => a[l + 1..r].trim().to_string(),
        _ => a.trim().to_string(),
    }
}

fn split_addrs(s: &str) -> Vec<String> {
    s.split([',', ';', '\n'])
        .map(bare_addr)
        .filter(|a| !a.is_empty())
        .collect()
}

#[derive(Deserialize)]
pub struct ComposeQuery {
    thread: Option<i64>,
}

pub async fn compose_form(
    State(s): State<AppState>,
    Query(q): Query<ComposeQuery>,
) -> AppResult<Markup> {
    let default_from = s
        .cfg
        .default_identity()
        .map(|i| i.email.clone())
        .unwrap_or_default();
    let Some(id) = q.thread else {
        let init = templates::ComposeInit {
            from: &default_from,
            to: "",
            subject: "",
            thread: None,
        };
        return Ok(templates::compose(
            &s.cfg.identities,
            &s.cfg.providers,
            &init,
        ));
    };
    let (t, msgs) =
        s.db.call(move |c| {
            Ok((
                threads::get_thread(c, id)?,
                threads::thread_messages(c, id)?,
            ))
        })
        .await?;
    let t = t.ok_or_else(|| AppError::not_found("thread not found"))?;
    let from = reply_identity(&s, &msgs);
    let last = msgs.last();
    // Replying to our own message → reply to its recipients.
    let to = match last {
        Some(m) if s.cfg.is_own_address(&m.from_addr) => m.to_addrs.join(", "),
        Some(m) => m.from_addr.clone(),
        None => String::new(),
    };
    let subject = if t.subject.to_ascii_lowercase().starts_with("re:") {
        t.subject.clone()
    } else {
        format!("Re: {}", t.subject)
    };
    let init = templates::ComposeInit {
        from: &from,
        to: &to,
        subject: &subject,
        thread: Some(id),
    };
    Ok(templates::compose(
        &s.cfg.identities,
        &s.cfg.providers,
        &init,
    ))
}

#[derive(Deserialize)]
pub struct SuggestQuery {
    #[serde(default)]
    q: String,
}

/// `GET /contacts/suggest?q=`: recipients known from the local cache, best first (JSON).
pub async fn suggest_contacts(
    State(s): State<AppState>,
    Query(q): Query<SuggestQuery>,
) -> AppResult<axum::Json<Vec<contacts::Contact>>> {
    let own: Vec<String> = s.cfg.identities.iter().map(|i| i.email.clone()).collect();
    let r =
        s.db.call(move |c| contacts::suggest(c, &q.q, &own, 8))
            .await?;
    Ok(axum::Json(r))
}

#[derive(Deserialize)]
pub struct SendForm {
    #[serde(default)]
    from: String,
    to: String,
    #[serde(default)]
    cc: String,
    #[serde(default)]
    bcc: String,
    #[serde(default)]
    subject: String,
    #[serde(default)]
    body: String,
    thread: Option<i64>,
    /// Follow-up reminder in days (empty = none).
    #[serde(default)]
    remind_days: String,
    /// Unix seconds, computed in the browser (send later); empty means now.
    #[serde(default, deserialize_with = "super::compose_extra::empty_as_none")]
    send_at: Option<i64>,
}

pub async fn send(State(s): State<AppState>, Form(f): Form<SendForm>) -> AppResult<Markup> {
    let to = split_addrs(&f.to);
    if to.is_empty() || to.iter().any(|a| !a.contains('@')) {
        return Err(AppError::bad("invalid recipient"));
    }
    let ident = s
        .cfg
        .identity(&f.from)
        .or_else(|| s.cfg.default_identity())
        .cloned()
        .ok_or_else(|| AppError::bad("no sending identity configured"))?;

    let (mut in_reply_to, mut references) = (None, Vec::new());
    if let Some(id) = f.thread {
        let last = s.db.call(move |c| threads::latest_message(c, id)).await?;
        if let Some(m) = last {
            references = m
                .references_header
                .as_deref()
                .unwrap_or_default()
                .split_whitespace()
                .map(str::to_string)
                .collect();
            references.push(m.message_id_header.clone());
            in_reply_to = Some(m.message_id_header);
        }
    }
    let (text, html) = render_markdown(&f.body);
    let email = OutgoingEmail {
        from: ident.email.clone(),
        from_name: ident.name.clone(),
        to,
        cc: split_addrs(&f.cc),
        bcc: split_addrs(&f.bcc),
        subject: f.subject,
        text,
        html: Some(html),
        message_id: generate_message_id(&ident.email),
        in_reply_to,
        references,
        ..Default::default()
    };
    let payload = serde_json::to_string(&email).map_err(|e| AppError::bad(e.to_string()))?;
    let now = now_unix();
    let (send_at, later) = super::compose_extra::plan_send_at(f.send_at, now)?;
    let from = ident.email;
    let id =
        s.db.call(move |c| outbox::enqueue(c, &from, &payload, send_at))
            .await?;
    if let (Some(t), Ok(days @ 1..=365)) = (f.thread, f.remind_days.trim().parse::<i64>()) {
        // Counted from the scheduled send time when the mail goes out later.
        let base = if later { send_at } else { now };
        let _ =
            s.db.call(move |c| thread_state::set_reminder(c, t, base + days * 86_400, now))
                .await?;
    }
    if later {
        return Ok(super::compose_extra_templates::scheduled_toast(
            send_at, now,
        ));
    }
    Ok(templates::toast(&id, outbox::UNDO_DELAY_SECS))
}

pub async fn cancel(State(s): State<AppState>, Path(id): Path<String>) -> AppResult<Markup> {
    let id2 = id.clone();
    let ok =
        s.db.call(move |c| outbox::cancel(c, &id2, now_unix()))
            .await?;
    if !ok {
        return Err(AppError(StatusCode::CONFLICT, "too late to undo".into()));
    }
    Ok(templates::note("Send cancelled"))
}
