//! Compose/reply form, `POST /send` (outbox, undo) and `DELETE /outbox/:id`.

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use maud::Markup;
use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;

use super::error::{AppError, AppResult};
use super::{AppState, UiEvent, templates};
use crate::db::push::{kv_get, kv_set};
use crate::db::threads::{self, Container, MessageRow};
use crate::db::workflow::GmailOp;
use crate::db::{DbResult, attachments, contacts, imap_queue, thread_state};
use crate::db::{now_unix, outbox, outbox_attachments, send_keys};
use crate::imap::ImapCommand;
use crate::imap::parse;
use crate::sender::quote::{self, Mode, Original, Quote};
use crate::sender::{Attachment, OutgoingEmail, generate_message_id, render_markdown};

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

/// Strict addr-spec: ASCII dot-atom local part, dotted hostname domain; no quotes, spaces,
/// control characters or angle brackets.
pub(crate) fn valid_addr(a: &str) -> bool {
    let Some((local, domain)) = a.rsplit_once('@') else {
        return false;
    };
    let atext = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-/=?^_`{|}~".contains(c);
    let local_ok = !local.is_empty()
        && local.len() <= 64
        && local
            .split('.')
            .all(|p| !p.is_empty() && p.chars().all(atext));
    let labels: Vec<&str> = domain.split('.').collect();
    let domain_ok = domain.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    local_ok && domain_ok
}

#[derive(Deserialize)]
pub struct ComposeQuery {
    thread: Option<i64>,
    /// `reply` (default), `all` or `forward`.
    #[serde(default)]
    mode: String,
    /// `1`: the form goes under the open thread (`#reply-slot`, v22 WP-B): class `inline`, no
    /// pane head, no context card (the mail is above it). Replies only.
    #[serde(default)]
    inline: Option<u8>,
    /// New mail only: open the server draft `new:<id>` (browser keys the form by it).
    #[serde(default)]
    draft: String,
}

/// Recipients per reply mode: (reply To, reply-all To, reply-all Cc).
fn reply_recipients(s: &AppState, last: &MessageRow) -> (String, String, String) {
    let own = |a: &String| s.cfg.is_own_address(&bare_addr(a));
    if own(&last.from_addr) {
        // Replying to our own message → its recipients.
        let to = last.to_addrs.join(", ");
        return (to.clone(), to, last.cc_addrs.join(", "));
    }
    let mut seen = vec![bare_addr(&last.from_addr).to_ascii_lowercase()];
    let mut keep = |v: &[String]| -> Vec<String> {
        v.iter()
            .filter(|a| !own(a))
            .filter(|a| {
                let b = bare_addr(a).to_ascii_lowercase();
                let new = !seen.contains(&b);
                seen.push(b);
                new
            })
            .cloned()
            .collect()
    };
    let mut all = vec![last.from_addr.clone()];
    all.extend(keep(&last.to_addrs));
    let cc = keep(&last.cc_addrs);
    (last.from_addr.clone(), all.join(", "), cc.join(", "))
}

fn prefixed(prefix: &str, subject: &str) -> String {
    if subject
        .to_ascii_lowercase()
        .starts_with(&prefix.to_ascii_lowercase())
    {
        subject.to_string()
    } else {
        format!("{prefix} {subject}")
    }
}

/// `new:<digits>` only; anything else opens the plain `new` draft.
fn draft_key(d: &str) -> &str {
    match d.strip_prefix("new:") {
        Some(r) if !r.is_empty() && r.len() <= 20 && r.bytes().all(|b| b.is_ascii_digit()) => d,
        _ => "",
    }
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
    if let Some(o) = super::agent_draft_routes::open(&s, &q.draft).await? {
        let from = if o.from.is_empty() {
            default_from.as_str()
        } else {
            o.from.as_str()
        };
        let init = templates::ComposeInit {
            from,
            to: &o.to,
            cc: &o.cc,
            subject: &o.subject,
            thread: o.thread,
            reply: None,
            fwd_files: &[],
            inline: false,
            draft: &o.init.key,
            body: &o.body,
            agent: Some(&o.init),
        };
        let all = s.db.call(|c| crate::db::projects::names(c)).await?;
        return Ok(templates::compose_in(
            &s.cfg.identities,
            &s.cfg.providers,
            &init,
            Some((&all, "")),
        ));
    }
    let Some(id) = q.thread else {
        let init = templates::ComposeInit {
            from: &default_from,
            to: "",
            cc: "",
            subject: "",
            thread: None,
            reply: None,
            fwd_files: &[],
            inline: false,
            draft: draft_key(&q.draft),
            body: "",
            agent: None,
        };
        let all = s.db.call(|c| crate::db::projects::names(c)).await?;
        return Ok(templates::compose_in(
            &s.cfg.identities,
            &s.cfg.providers,
            &init,
            Some((&all, "")),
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
    let Some(last) = msgs.last() else {
        return Err(AppError::not_found("thread has no messages"));
    };
    let mode = Mode::parse(&q.mode);
    let (reply_to, all_to, all_cc) = reply_recipients(&s, last);
    let ctx = super::reply_templates::ReplyCtx {
        mode,
        reply_to: &reply_to,
        all_to: &all_to,
        all_cc: &all_cc,
        re_subject: prefixed("Re:", &t.subject),
        fwd_subject: prefixed("Fwd:", &t.subject),
        last,
    };
    let (to, cc, subject) = match mode {
        Mode::Reply => (reply_to.as_str(), "", ctx.re_subject.as_str()),
        Mode::ReplyAll => (all_to.as_str(), all_cc.as_str(), ctx.re_subject.as_str()),
        Mode::Forward => ("", "", ctx.fwd_subject.as_str()),
    };
    let gm = last.gm_msgid;
    let fwd_files = if last.has_attachments {
        s.db.call(move |c| attachments::for_messages(c, &[gm]))
            .await?
            .remove(&gm)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let init = templates::ComposeInit {
        from: &from,
        to,
        cc,
        subject,
        thread: Some(id),
        reply: Some(&ctx),
        fwd_files: &fwd_files,
        inline: q.inline == Some(1),
        draft: "",
        body: "",
        agent: None,
    };
    // The thread's project is preselected when it has exactly one.
    let (all, mine) =
        s.db.call(move |c| {
            Ok((
                crate::db::projects::names(c)?,
                crate::db::projects::thread_projects(c, id)?,
            ))
        })
        .await?;
    let pre = if mine.len() == 1 {
        mine[0].as_str()
    } else {
        ""
    };
    Ok(templates::compose_in(
        &s.cfg.identities,
        &s.cfg.providers,
        &init,
        Some((&all, pre)),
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
    /// `reply` / `all` / `forward` (only `forward` changes the body).
    #[serde(default)]
    mode: String,
    /// `below` (default), `selection`, `none`.
    #[serde(default)]
    quote: String,
    /// Quoted text as shown (and maybe edited) in the form; equal to the original = unedited.
    #[serde(default)]
    quote_body: Option<String>,
    /// Browser offset east of UTC in minutes, for the attribution date.
    #[serde(default, deserialize_with = "super::compose_extra::empty_as_none")]
    tz: Option<i64>,
    /// Comma-separated ids of uploads (`POST /uploads`) to attach.
    #[serde(default)]
    atts: String,
    /// Comma-separated indices of the forwarded original's attachments the user removed.
    #[serde(default)]
    fwd_drop: String,
    /// "Edit and resend" (`resend_routes`): failed row whose files move onto the new mail and
    /// which is dropped once that is queued.
    #[serde(default)]
    resend: String,
    /// Comma-separated file ids of the failed row removed in the resend form (fix WP-2).
    #[serde(default)]
    resend_drop: String,
    /// `stay` (default) / `done` / `waiting`: where a replied-to thread goes with the send.
    #[serde(default)]
    after: String,
    /// `1`: "Send separately" (new mail only): one mail per To address, nobody sees the others.
    #[serde(default)]
    separate: String,
    /// Project (name) the sent mail's conversation joins once Gmail files the copy; unknown =
    /// 400 and nothing stored.
    #[serde(default)]
    project: String,
    /// `1`: create `project` when it does not exist (same transaction as the send).
    #[serde(default)]
    create_project: String,
    /// Key of the agent draft this form came from (`agent:<grant>:<n>`); empty = none.
    #[serde(default)]
    agent_draft: String,
    /// Comma-separated first-contact addresses the owner ticked ("I know this recipient").
    #[serde(default)]
    ack: String,
    /// One-time key of a browser send (offline outbox): a replay with a used key answers with
    /// the first send (`db::send_keys`); empty = none.
    #[serde(default)]
    client_key: String,
}

/// Where a sent reply puts its thread (`after` field of `POST /send`).
fn parse_after(s: &str) -> AppResult<Option<Container>> {
    match s {
        "" | "stay" => Ok(None),
        "done" => Ok(Some(Container::Done)),
        "waiting" => Ok(Some(Container::Waiting)),
        _ => Err(AppError::bad("invalid value for after")),
    }
}

fn after_key(outbox_id: &str) -> String {
    format!("after_send:{outbox_id}")
}

/// Record that queued outbox row `outbox_id` moved thread `thrid` from `prev` to `to`, so a
/// cancel of the row (undo send) moves it back ([`undo_after_send`]). Used by RSVP answers.
pub(crate) fn record_after_send(
    c: &Connection,
    outbox_id: &str,
    thrid: i64,
    prev: Container,
    to: Container,
) -> DbResult<()> {
    let v = serde_json::json!({"thrid": thrid, "prev": prev.as_str(), "to": to.as_str()});
    kv_set(c, &after_key(outbox_id), &v.to_string())
}

/// Move a thread and queue the Gmail label mirror inside the caller's transaction. Returns the
/// previous container when something moved (`None`: unknown thread or already there).
fn move_in_txn(c: &Connection, gm_thrid: i64, target: Container) -> DbResult<Option<Container>> {
    let todo_ops = thread_state::clear_todo_for_move(c, gm_thrid)?;
    let Some(prev) = threads::set_container(c, gm_thrid, target)? else {
        return Ok(None);
    };
    let now = now_unix();
    for op in crate::db::workflow::merge_ops(todo_ops) {
        imap_queue::push_gmail_op(c, op, now)?;
    }
    if prev == target {
        return Ok(None);
    }
    let (add, remove) = crate::imap::sync::thread_move_delta(Some(prev), target);
    let op = GmailOp::Labels {
        gm_thrid: Some(gm_thrid),
        uids: threads::thread_uids(c, gm_thrid)?,
        add,
        remove,
    };
    imap_queue::push_gmail_op(c, op, now)?;
    Ok(Some(prev))
}

fn wake(s: &AppState) {
    let _ = s.imap_tx.try_send(ImapCommand::Wake);
}

const MB: u64 = 1024 * 1024;

/// "26 MB", "25.1 MB": rounded up to a tenth so a value over the limit never reads as equal.
fn mb(n: u64) -> String {
    let tenths = (n * 10).div_ceil(MB);
    if tenths.is_multiple_of(10) {
        format!("{} MB", tenths / 10)
    } else {
        format!("{}.{} MB", tenths / 10, tenths % 10)
    }
}

fn split_ids(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect()
}

/// The forwarded original's attachments (re-fetched from Gmail) minus the dropped indices.
async fn forwarded_files(
    s: &AppState,
    m: &MessageRow,
    drop: &[usize],
) -> AppResult<Vec<Attachment>> {
    if !m.has_attachments {
        return Ok(Vec::new());
    }
    let raw = super::attachments::fetch_raw(s, m.gm_msgid)
        .await
        .map_err(|AppError(st, msg)| {
            AppError(
                st,
                format!("Could not copy the original's attachments: {msg} Nothing was sent."),
            )
        })?;
    Ok(parse::attachments(&raw)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !drop.contains(i))
        .map(|(_, (meta, data))| Attachment {
            filename: super::attachments::safe_filename(&meta.filename),
            content_type: meta.content_type,
            data,
        })
        .collect())
}

/// The user's text plus the quote / forward block chosen in the form.
/// An agent draft's composer shows no quote box, so it quotes nothing unless the form names a
/// quote: the owner sends what they saw (the latest message may be mail kept from the agent).
fn quote_choice(f: &SendForm) -> Quote {
    if !f.agent_draft.is_empty() && f.quote.is_empty() {
        Quote::None
    } else {
        Quote::parse(&f.quote)
    }
}

fn reply_body(f: &SendForm, last: Option<&MessageRow>) -> (String, String) {
    let (text, html) = render_markdown(&f.body);
    let Some(m) = last else { return (text, html) };
    let norm = |s: &str| s.replace("\r\n", "\n").trim().to_string();
    let edited = f
        .quote_body
        .as_deref()
        .filter(|q| norm(q) != norm(&m.body_text));
    let o = Original {
        from_name: &m.from_name,
        from_addr: &m.from_addr,
        to: &m.to_addrs,
        cc: &m.cc_addrs,
        subject: &m.subject,
        date: m.received_at,
        text: &m.body_text,
        html: m.body_html_clean.as_deref(),
        has_attachments: m.has_attachments,
    };
    let q = quote::build(
        Mode::parse(&f.mode),
        quote_choice(f),
        &o,
        edited,
        f.tz.unwrap_or(0),
    );
    quote::assemble(&text, &html, q.as_ref())
}

/// Result of a queued send.
pub(crate) struct Sent {
    pub id: String,
    pub later: bool,
    pub send_at: i64,
    pub now: i64,
    /// Where the after-send move put the replied-to thread.
    pub moved_to: Option<Container>,
}

pub async fn send(State(s): State<AppState>, Form(f): Form<SendForm>) -> AppResult<Markup> {
    let key = f.client_key.clone();
    if key.is_empty() {
        let r = send_core(&s, f).await?;
        return Ok(sent_toast(r.later, &r.id, r.send_at, r.now));
    }
    if !send_keys::valid(&key) {
        return Err(AppError::bad("invalid client key"));
    }
    let k = key.clone();
    match s
        .db
        .call(move |c| send_keys::claim(c, &k, now_unix()))
        .await?
    {
        send_keys::Claim::Done(u) => {
            return Ok(sent_toast(u.later, &u.outbox_id, u.send_at, now_unix()));
        }
        send_keys::Claim::Busy => {
            return Err(AppError(StatusCode::CONFLICT, "already sending".into()));
        }
        send_keys::Claim::Fresh => {}
    }
    match send_core(&s, f).await {
        Ok(r) => {
            let u = send_keys::Used {
                outbox_id: r.id.clone(),
                later: r.later,
                send_at: r.send_at,
            };
            s.db.call(move |c| send_keys::finish(c, &key, &u)).await?;
            Ok(sent_toast(r.later, &r.id, r.send_at, r.now))
        }
        Err(e) => {
            let _ = s.db.call(move |c| send_keys::release(c, &key)).await;
            Err(e)
        }
    }
}

/// The answer to a send: "Sending… Undo" (undo window left), or the scheduled note.
fn sent_toast(later: bool, id: &str, send_at: i64, now: i64) -> Markup {
    if later {
        return super::compose_extra_templates::scheduled_toast(send_at, now);
    }
    // A replay answers with the undo window that is left.
    templates::toast(id, (send_at - now).clamp(0, outbox::UNDO_DELAY_SECS))
}

/// One API array element = one address (`Doe, John <a@b>` has a comma inside the name), so
/// each is reduced to its bare address before the list is joined for the form's splitter.
fn join_addrs(v: &[String]) -> String {
    v.iter()
        .map(|a| bare_addr(a))
        .collect::<Vec<_>>()
        .join(", ")
}

impl SendForm {
    /// Build the form from the mobile API's `SendIn`; `after` is the `after_send` pref (`stay` /
    /// `done` / `waiting`), used when the request names none.
    pub(crate) fn from_api(i: &super::api::model::SendIn, after: &str) -> Self {
        let mode = match i.mode.as_str() {
            "reply" => "reply",
            "reply_all" => "all",
            "forward" => "forward",
            _ => "",
        };
        let thread = i.thread.as_deref().and_then(|t| t.parse().ok());
        // As the web composer: a forward is not an answer (the thread stays); an explicit
        // `after` wins over the pref; new mail never moves anything.
        let after = match (thread, mode) {
            (None, _) => "",
            (Some(_), "forward") => "stay",
            (Some(_), _) => i.after.as_deref().unwrap_or(after),
        };
        Self {
            from: i.from.clone(),
            to: join_addrs(&i.to),
            cc: join_addrs(i.cc.as_deref().unwrap_or_default()),
            bcc: join_addrs(i.bcc.as_deref().unwrap_or_default()),
            subject: i.subject.clone(),
            body: i.body.clone(),
            thread,
            remind_days: String::new(),
            send_at: i.send_at,
            mode: mode.into(),
            quote: if i.quote == "none" { "none" } else { "below" }.into(),
            quote_body: None,
            // `tzo` is `getTimezoneOffset()` (minutes west of UTC); the form's `tz` is east.
            tz: Some(-i.tzo),
            atts: i.uploads.clone().unwrap_or_default().join(","),
            fwd_drop: String::new(),
            resend: i.resend_of.clone().unwrap_or_default(),
            resend_drop: String::new(),
            after: after.into(),
            separate: String::new(),
            project: i.project.clone().unwrap_or_default(),
            create_project: String::new(),
            // A mobile send of an agent draft gets the same first-contact check as the web
            // composer (no ticks: the app cannot show them, so a first contact is refused).
            agent_draft: i
                .draft_key
                .clone()
                .filter(|k| super::agent_draft_routes::is_agent_key(k))
                .unwrap_or_default(),
            ack: String::new(),
            client_key: String::new(),
        }
    }
}

pub(crate) async fn send_core(s: &AppState, f: SendForm) -> AppResult<Sent> {
    let s = s.clone();
    let after = parse_after(&f.after)?;
    let to = split_addrs(&f.to);
    let (cc, bcc) = (split_addrs(&f.cc), split_addrs(&f.bcc));
    if to.is_empty() || to.iter().chain(&cc).chain(&bcc).any(|a| !valid_addr(a)) {
        return Err(AppError::bad("invalid recipient"));
    }
    let all: Vec<String> = to.iter().chain(&cc).chain(&bcc).cloned().collect();
    super::agent_draft_routes::check_send(&s, &f.agent_draft, &f.ack, &all).await?;
    // "Send separately": one copy per distinct To address (case-insensitive); fewer than two
    // addresses is an ordinary send.
    let separate = matches!(f.separate.as_str(), "1" | "true" | "on") && {
        let mut seen = std::collections::HashSet::new();
        to.iter()
            .filter(|a| seen.insert(a.to_ascii_lowercase()))
            .count()
            >= 2
    };
    if separate {
        if f.thread.is_some()
            || !f.resend.is_empty()
            || matches!(f.mode.as_str(), "reply" | "all" | "forward")
        {
            return Err(AppError::bad("send separately is only for new mail"));
        }
        if !cc.is_empty() || !bcc.is_empty() {
            return Err(AppError::bad("send separately cannot use Cc or Bcc"));
        }
    }
    let ident = s
        .cfg
        .identity(&f.from)
        .or_else(|| s.cfg.default_identity())
        .cloned()
        .ok_or_else(|| AppError::bad("no sending identity configured"))?;

    let (mut in_reply_to, mut references) = (None, Vec::new());
    let mut last = None;
    if let Some(id) = f.thread {
        last = s.db.call(move |c| threads::latest_message(c, id)).await?;
        if let Some(m) = &last {
            (in_reply_to, references) =
                crate::sender::reply_headers(&m.message_id_header, m.references_header.as_deref());
        }
    }
    let ids = split_ids(&f.atts);
    let resend_drop = split_ids(&f.resend_drop);
    let uploads = if ids.is_empty() {
        Vec::new()
    } else {
        let ids2 = ids.clone();
        s.db.call(move |c| outbox_attachments::pending_meta(c, &ids2))
            .await?
            .ok_or_else(gone_file)?
    };
    let drop: Vec<usize> = f
        .fwd_drop
        .split(',')
        .filter_map(|p| p.trim().parse().ok())
        .collect();
    let forwarded = match &last {
        Some(m) if Mode::parse(&f.mode) == Mode::Forward => forwarded_files(&s, m, &drop).await?,
        _ => Vec::new(),
    };
    let resent = if f.resend.is_empty() {
        Vec::new()
    } else {
        let r = f.resend.clone();
        s.db.call(move |c| {
            Ok(match outbox::get(c, &r)? {
                Some(row) if row.status == outbox::OutboxStatus::Failed => {
                    Some(outbox_attachments::list(c, &r)?)
                }
                _ => None,
            })
        })
        .await?
        .ok_or_else(resend_gone)?
    };
    let total: u64 = uploads.iter().map(|m| m.size).sum::<u64>()
        + forwarded.iter().map(|a| a.data.len() as u64).sum::<u64>()
        + resent
            .iter()
            .filter(|m| !resend_drop.contains(&m.id))
            .map(|m| m.size)
            .sum::<u64>();
    let (label, limit) = s
        .cfg
        .providers
        .get(&ident.provider)
        .map_or(("Gmail", 25 * MB), |p| {
            (p.label(), p.max_attachment_bytes())
        });
    if total > limit {
        return Err(AppError(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "Attachments are {}; {label} accepts up to {}. Remove some files or send a link.",
                mb(total),
                mb(limit)
            ),
        ));
    }
    let (text, html) = reply_body(&f, last.as_ref());
    let email = OutgoingEmail {
        from: ident.email.clone(),
        from_name: ident.name.clone(),
        to,
        cc,
        bcc,
        subject: f.subject,
        text,
        html: Some(html),
        message_id: generate_message_id(&ident.email),
        in_reply_to,
        references,
        ..Default::default()
    };
    let project = f.project.trim().to_string();
    let create_project = super::workflow_routes::bool_field(&f.create_project)?;
    let payloads = if separate {
        let mut seen = std::collections::HashSet::new();
        let tos: Vec<String> = email
            .to
            .iter()
            .filter(|a| seen.insert(a.to_ascii_lowercase()))
            .cloned()
            .collect();
        tos.into_iter()
            .map(|a| OutgoingEmail {
                to: vec![a],
                message_id: generate_message_id(&ident.email),
                ..email.clone()
            })
            .collect()
    } else {
        vec![email]
    };
    let message_ids: Vec<String> = payloads.iter().map(|p| p.message_id.clone()).collect();
    let payloads = payloads
        .iter()
        .map(serde_json::to_string)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::bad(e.to_string()))?;
    let now = now_unix();
    let (send_at, later) = super::compose_extra::plan_send_at(f.send_at, now)?;
    let (from, resend) = (ident.email, f.resend);
    let thread = f.thread;
    let (id, moved, created_project) =
        s.db.call(move |c| {
            // One transaction: the new row, its files, the failed row's removal and the
            // after-send move land together.
            let tx = c.transaction()?;
            // Unknown project: 400, nothing stored (the transaction rolls back).
            let mut created = false;
            let label = if project.is_empty() {
                None
            } else {
                created = crate::db::projects::find(&tx, &project)?.is_none();
                match crate::db::projects::resolve(&tx, &project, create_project, now) {
                    Ok(n) => Some(crate::db::projects::label_of(&n)),
                    Err(crate::db::projects::ProjectError::Db(e)) => return Err(e),
                    Err(e) => return Ok(Err(AppError::bad(e.to_string()))),
                }
            };
            // Checked again under the same connection: a file can only join one mail.
            if !ids.is_empty() && outbox_attachments::pending_meta(&tx, &ids)?.is_none() {
                return Ok(Err(gone_file()));
            }
            let id = outbox::enqueue(&tx, &from, &payloads[0], send_at)?;
            if let Some(l) = &label {
                crate::db::projects::add_pending(&tx, &message_ids[0], &id, l, now)?;
            }
            outbox_attachments::attach(&tx, &id, &ids)?;
            for (i, a) in forwarded.iter().enumerate() {
                outbox_attachments::add_forwarded(&tx, &id, ids.len() + i, a, now)?;
            }
            // "Send separately": the other copies get their own rows and copies of the files;
            // the batch id is the undo id (cancels all rows).
            let id = if payloads.len() > 1 {
                let batch = uuid::Uuid::new_v4().to_string();
                outbox::set_batch(&tx, &id, &batch)?;
                for (i, p) in payloads.iter().enumerate().skip(1) {
                    let other = outbox::enqueue(&tx, &from, p, send_at)?;
                    if let Some(l) = &label {
                        crate::db::projects::add_pending(&tx, &message_ids[i], &other, l, now)?;
                    }
                    outbox_attachments::copy_files(&tx, &id, &other, now)?;
                    outbox::set_batch(&tx, &other, &batch)?;
                }
                batch
            } else {
                id
            };
            if !resend.is_empty() {
                // Still failed (not resent or discarded meanwhile): its files move onto the
                // new row, then the row goes
                // (kept aside so an undo of the new mail puts both back).
                if !outbox::take_for_resend(
                    &tx,
                    &resend,
                    &id,
                    ids.len() + forwarded.len(),
                    &resend_drop,
                )? {
                    return Ok(Err(resend_gone()));
                }
            }
            // Keys of sends that are no longer queued (sent, failed, cancelled) are dropped here.
            tx.execute(
                "DELETE FROM app_kv WHERE key LIKE 'after_send:%'
                   AND substr(key, 12) NOT IN (SELECT id FROM outbox WHERE status = 'queued')",
                [],
            )?;
            let mut moved = None;
            // A To do stays a To do when answered: `after` only moves ordinary threads.
            let todo = match thread {
                Some(t) => thread_state::get(&tx, t)?.is_some_and(|st| st.todo),
                None => false,
            };
            if let (Some(t), Some(target), false) = (thread, after, todo)
                && let Some(prev) = move_in_txn(&tx, t, target)?
            {
                let v =
                    serde_json::json!({"thrid": t, "prev": prev.as_str(), "to": target.as_str()});
                kv_set(&tx, &after_key(&id), &v.to_string())?;
                moved = Some(t);
            }
            tx.commit()?;
            Ok(Ok((id, moved, created)))
        })
        .await??;
    if created_project {
        wake(&s);
    }
    if let Some(t) = moved {
        wake(&s);
        let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: t });
    }
    if let (Some(t), Ok(days @ 1..=365)) = (f.thread, f.remind_days.trim().parse::<i64>()) {
        // Counted from the scheduled send time when the mail goes out later.
        let base = if later { send_at } else { now };
        let _ =
            s.db.call(move |c| thread_state::set_reminder(c, t, base + days * 86_400, now))
                .await?;
    }
    let moved_to = moved.and(after);
    Ok(Sent {
        id,
        later,
        send_at,
        now,
        moved_to,
    })
}

fn gone_file() -> AppError {
    AppError::bad("An attached file is no longer available. Remove it and attach it again.")
}

fn resend_gone() -> AppError {
    AppError(
        StatusCode::CONFLICT,
        "The failed message was already resent or discarded.".into(),
    )
}

/// Undo the after-send move recorded for outbox row `id` (key `after_send:<id>`, always
/// deleted): the thread goes back only while it is still where the send put it. Returns the
/// thread when it moved. Runs inside the caller's transaction; the caller wakes the worker.
pub(crate) fn undo_after_send(tx: &Connection, id: &str) -> DbResult<Option<i64>> {
    let key = after_key(id);
    let Some(raw) = kv_get(tx, &key)? else {
        return Ok(None);
    };
    tx.execute("DELETE FROM app_kv WHERE key = ?1", [&key])?;
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    let (Some(t), Some(prev), Some(to)) = (
        v["thrid"].as_i64(),
        v["prev"].as_str().and_then(|p| p.parse::<Container>().ok()),
        v["to"].as_str(),
    ) else {
        return Ok(None);
    };
    let now_in: Option<String> = tx
        .query_row(
            "SELECT container FROM threads WHERE gm_thrid = ?1",
            [t],
            |r| r.get(0),
        )
        .optional()?;
    if now_in.as_deref() == Some(to) && move_in_txn(tx, t, prev)?.is_some() {
        return Ok(Some(t));
    }
    Ok(None)
}

pub async fn cancel(State(s): State<AppState>, Path(id): Path<String>) -> AppResult<Markup> {
    cancel_core(&s, &id).await?;
    Ok(templates::note("Send cancelled"))
}

/// Cancel a queued send (or a batch) inside its undo window; 409 when too late.
pub(crate) async fn cancel_core(s: &AppState, id: &str) -> AppResult<()> {
    let id2 = id.to_string();
    let restored =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            // A "Send separately" toast carries the batch id: all its rows go, or none.
            if !outbox::cancel(&tx, &id2, now_unix())?
                && !outbox::cancel_batch(&tx, &id2, now_unix())?
            {
                return Ok(None);
            }
            let restored = Some(undo_after_send(&tx, &id2)?);
            tx.commit()?;
            Ok(restored)
        })
        .await?;
    let Some(restored) = restored else {
        return Err(AppError(StatusCode::CONFLICT, "too late to undo".into()));
    };
    if let Some(t) = restored {
        wake(s);
        let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: t });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::valid_addr;

    #[test]
    fn strict_addr_spec() {
        for ok in ["a@x.com", "first.last+tag@mail.example.co", "o'neil@x.io"] {
            assert!(valid_addr(ok), "{ok}");
        }
        for bad in [
            "nobody",
            "a@b",
            "a b@x.com",
            "a@x.com\r\nBcc: z@y.com",
            "<a@x.com>",
            "\"a\"@x.com",
            "a..b@x.com",
            ".a@x.com",
            "a@-x.com",
            "a@x..com",
            "a@x.com;b@y.com",
            "a@@x.com",
            "a@x_y.com",
            "é@x.com",
        ] {
            assert!(!valid_addr(bad), "{bad:?}");
        }
    }
}
