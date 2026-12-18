//! Workflow endpoints (docs/workflow-api.md): stacks, needs-action, user labels,
//! spam, smart rules. Every handler answers with an HTML fragment
//! ([`super::workflow_templates`]) or, with `Accept: application/json`, the same data
//! as JSON. Mutations change SQLite first, then queue the mirroring Gmail ops.

use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use maud::Markup;
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use super::error::{AppError, AppResult};
use super::workflow_templates as tpl;
use super::{AppState, UiEvent};
use crate::db::smart_rules::{self, RuleError, RuleInput};
use crate::db::workflow::{self as wf, GmailOp};
use crate::db::{Container, DbResult};
use crate::imap::{ImapCommand, SpamAction};
use crate::workflow::smart::{self, Action, Conditions, Effects};

const PAGE: i64 = 200;
/// How long a handler waits for an IMAP round trip (LIST, spam fetch / move).
const IMAP_WAIT: Duration = Duration::from_secs(60);

/// All workflow routes (merged into the main router before auth and state).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/groups", get(groups))
        .route("/groups/threads", get(group_threads))
        .route("/groups/action", post(group_action))
        .route("/groups/recompute", post(groups_recompute))
        .route("/needs-action", get(needs_action))
        .route("/threads/{id}/needs-action", post(set_needs_action))
        .route(
            "/threads/{id}/labels",
            get(thread_labels).post(edit_thread_labels),
        )
        .route("/labels", get(labels))
        .route("/labels/refresh", post(labels_refresh))
        .route("/labels/threads", get(label_threads))
        .route("/spam", get(spam))
        .route("/spam/refresh", post(spam_refresh))
        .route("/spam/{id}/not-spam", post(spam_not_spam))
        .route("/spam/{id}/delete", post(spam_delete))
        .route("/smart-rules", get(rules_list).post(rule_create))
        .route("/smart-rules/dry-run", post(rule_dry_run))
        .route(
            "/smart-rules/{id}",
            get(rule_get)
                .post(rule_update)
                .put(rule_update)
                .delete(rule_delete),
        )
        .route("/smart-rules/{id}/enabled", post(rule_enabled))
        .route("/smart-rules/{id}/position", post(rule_position))
        .route("/smart-rules/{id}/apply", post(rule_apply))
}

// ---- response helpers ------------------------------------------------------------

pub(crate) fn wants_json(h: &HeaderMap) -> bool {
    h.get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("application/json"))
}

/// JSON (on `Accept: application/json`) or the HTML fragment.
pub(crate) fn reply<T: Serialize>(
    h: &HeaderMap,
    data: &T,
    html: impl FnOnce(&T) -> Markup,
) -> Response {
    if wants_json(h) {
        axum::Json(data).into_response()
    } else {
        html(data).into_response()
    }
}

/// [`reply`] plus `HX-Trigger: mail-changed` (lists refresh after a mutation).
pub(crate) fn changed<T: Serialize>(
    h: &HeaderMap,
    data: &T,
    html: impl FnOnce(&T) -> Markup,
) -> Response {
    let mut r = reply(h, data, html);
    r.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    r
}

fn parse_container_opt(s: &Option<String>) -> AppResult<Option<Container>> {
    match s.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(c) => c.parse().map(Some).map_err(AppError::bad),
    }
}

pub(crate) fn bool_field(v: &str) -> AppResult<bool> {
    match v.trim() {
        "1" | "true" | "on" | "yes" => Ok(true),
        "0" | "false" | "off" | "no" | "" => Ok(false),
        x => Err(AppError::bad(format!("bad boolean `{x}`"))),
    }
}

fn check_label(label: &str) -> AppResult<String> {
    let l = label.trim();
    if !crate::imap::labels::is_user_label(l) || l.contains(['\r', '\n']) {
        return Err(AppError::bad(format!("`{l}` is not a user label")));
    }
    Ok(l.to_string())
}

/// The error every failed `imap_queue` insert answers with (503, nothing was changed).
pub(crate) fn queue_failed(e: impl std::fmt::Display) -> AppError {
    tracing::warn!(error = %e, "imap_queue insert failed");
    AppError(
        StatusCode::SERVICE_UNAVAILABLE,
        "Could not queue the Gmail change; nothing was changed. Retry.".into(),
    )
}

/// Store Gmail ops as `imap_queue` rows, in order, inside the caller's transaction.
pub(crate) fn push_ops(c: &rusqlite::Connection, ops: Vec<GmailOp>) -> DbResult<()> {
    let now = crate::db::now_unix();
    for op in ops {
        crate::db::imap_queue::push_gmail_op(c, op, now)?;
    }
    Ok(())
}

/// Undo a delete inside the undo window. A past-due `Delete/<date>` schedule is cleared (Gmail
/// ops queued), so the daily job does not trash the restored thread again.
pub(crate) async fn untrash_clearing(
    s: &AppState,
    id: i64,
) -> AppResult<crate::db::trash::Untrash> {
    let today = crate::db::now_unix().div_euclid(86_400);
    let r =
        s.db.call(move |c| {
            use crate::workflow::delete_after as da;
            let tx = c.transaction()?;
            let mut woke = false;
            let r = crate::db::trash::untrash(&tx, id)?;
            if r == crate::db::trash::Untrash::Restored {
                let have = wf::thread_labels(&tx, id)?;
                let mut remove: Vec<String> = have
                    .iter()
                    .filter(|l| da::parse(l).is_some_and(|d| d <= today))
                    .cloned()
                    .collect();
                let left = have
                    .iter()
                    .any(|l| da::parse(l).is_some() && !remove.contains(l));
                if !remove.is_empty() && !left {
                    remove.extend(
                        have.iter()
                            .filter(|l| l.eq_ignore_ascii_case(da::TO_BE_DELETED))
                            .cloned(),
                    );
                }
                if !remove.is_empty() {
                    let e = crate::workflow::smart::Effects {
                        remove_labels: remove,
                        ..Default::default()
                    };
                    if let Some(a) = wf::apply_effects(&tx, id, &e)? {
                        woke = !a.ops.is_empty();
                        push_ops(&tx, wf::merge_ops(a.ops))?;
                    }
                }
            }
            tx.commit()?;
            Ok((r, woke))
        })
        .await
        .map_err(queue_failed)?;
    if r.1 {
        let _ = s.imap_tx.try_send(ImapCommand::Wake);
    }
    Ok(r.0)
}

pub(crate) fn notify(s: &AppState, ids: &[i64]) {
    for &gm_thrid in ids {
        let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid });
    }
}

/// Send a command carrying an ack and wait for the IMAP worker's answer.
async fn imap_call<T>(
    s: &AppState,
    make: impl FnOnce(oneshot::Sender<Result<T, String>>) -> ImapCommand,
) -> AppResult<T> {
    let (tx, rx) = oneshot::channel();
    s.imap_tx
        .send(make(tx))
        .await
        .map_err(|_| AppError(StatusCode::SERVICE_UNAVAILABLE, "imap worker gone".into()))?;
    match tokio::time::timeout(IMAP_WAIT, rx).await {
        Ok(Ok(Ok(v))) => Ok(v),
        Ok(Ok(Err(e))) => Err(AppError(StatusCode::BAD_GATEWAY, e)),
        Ok(Err(_)) => Err(AppError(
            StatusCode::SERVICE_UNAVAILABLE,
            "imap worker dropped the request".into(),
        )),
        Err(_) => Err(AppError(
            StatusCode::GATEWAY_TIMEOUT,
            "imap request timed out".into(),
        )),
    }
}

/// Apply the same effects to many threads in one transaction; queue merged ops.
pub(super) async fn apply_bulk(s: &AppState, ids: Vec<i64>, eff: Effects) -> AppResult<BulkResult> {
    let me = super::routes::my_addrs(s);
    let changed =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let mut changed = Vec::new();
            let mut ops = Vec::new();
            let now = crate::db::now_unix();
            for id in ids {
                crate::db::triage_log::record_effects(&tx, id, &eff, "bulk", &me, now)?;
                if let Some(a) = wf::apply_effects(&tx, id, &eff)? {
                    changed.push(id);
                    ops.extend(a.ops);
                }
            }
            push_ops(&tx, wf::merge_ops(ops))?;
            tx.commit()?;
            Ok(changed)
        })
        .await
        .map_err(queue_failed)?;
    let _ = s.imap_tx.try_send(ImapCommand::Wake);
    notify(s, &changed);
    Ok(BulkResult {
        threads: changed.len(),
        changed,
    })
}

#[derive(Debug, Serialize)]
pub struct BulkResult {
    pub threads: usize,
    pub changed: Vec<i64>,
}

// ---- stacks --------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ContainerQuery {
    container: Option<String>,
}

/// `GET /groups?container=`: stacks with counts (default: every container but done).
pub async fn groups(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ContainerQuery>,
) -> AppResult<Response> {
    let c = parse_container_opt(&q.container)?;
    let list = s.db.call(move |conn| wf::list_groups(conn, c)).await?;
    Ok(reply(&h, &list, |l| tpl::groups(l, c)))
}

#[derive(Deserialize)]
pub struct GroupQuery {
    key: String,
    container: Option<String>,
}

/// `GET /groups/threads?key=&container=`: threads of one stack.
pub async fn group_threads(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<GroupQuery>,
) -> AppResult<Response> {
    let c = parse_container_opt(&q.container)?;
    let key = q.key.clone();
    let list =
        s.db.call(move |conn| wf::group_threads(conn, &key, c, PAGE))
            .await?;
    Ok(reply(&h, &list, |l| tpl::group_threads(&q.key, l)))
}

#[derive(Deserialize)]
pub struct GroupActionForm {
    key: String,
    /// `archive` | `read` | `label` | `unlabel`.
    action: String,
    #[serde(default)]
    label: String,
    container: Option<String>,
}

/// `POST /groups/action`: bulk archive / mark read / (un)label a whole stack.
pub async fn group_action(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<GroupActionForm>,
) -> AppResult<Response> {
    let c = parse_container_opt(&f.container)?;
    let mut eff = Effects::default();
    match f.action.as_str() {
        "archive" => eff.container = Some(Container::Done),
        "read" => eff.mark_read = true,
        "label" => eff.add_labels.push(check_label(&f.label)?),
        "unlabel" => eff.remove_labels.push(check_label(&f.label)?),
        a => return Err(AppError::bad(format!("unknown action `{a}`"))),
    }
    let key = f.key.clone();
    let ids =
        s.db.call(move |conn| wf::group_thread_ids(conn, &key, c))
            .await?;
    let r = apply_bulk(&s, ids, eff).await?;
    Ok(changed(&h, &r, |r| {
        tpl::note(&format!("{} thread(s) updated", r.threads))
    }))
}

#[derive(Serialize)]
pub struct Recomputed {
    changed: usize,
}

/// `POST /groups/recompute`: re-run grouping over stored mail (after config edits).
pub async fn groups_recompute(State(s): State<AppState>, h: HeaderMap) -> AppResult<Response> {
    let cfg = std::sync::Arc::clone(&s.cfg);
    let n = s.db.call(move |c| wf::recompute_groups(c, &cfg)).await?;
    Ok(changed(&h, &Recomputed { changed: n }, |r| {
        tpl::note(&format!("{} thread(s) regrouped", r.changed))
    }))
}

// ---- needs action ----------------------------------------------------------------------

/// `GET /needs-action`: flagged threads (not done), newest first.
pub async fn needs_action(State(s): State<AppState>, h: HeaderMap) -> AppResult<Response> {
    let list = s.db.call(|c| wf::needs_action_threads(c, PAGE)).await?;
    Ok(reply(&h, &list, |l| tpl::needs_action(l)))
}

#[derive(Deserialize)]
pub struct ValueForm {
    value: String,
}

/// `POST /threads/:id/needs-action` (`value=true|false`).
pub async fn set_needs_action(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<ValueForm>,
) -> AppResult<Response> {
    let on = bool_field(&f.value)?;
    let info =
        s.db.call(move |c| {
            if !wf::set_needs_action(c, id, on)? {
                return Ok(None);
            }
            wf::thread_info(c, id)
        })
        .await?
        .ok_or_else(|| AppError::not_found("thread not found"))?;
    notify(&s, &[id]);
    Ok(changed(&h, &info, tpl::thread_row))
}

// ---- labels -------------------------------------------------------------------------------

/// `GET /labels`: user labels with thread counts.
pub async fn labels(State(s): State<AppState>, h: HeaderMap) -> AppResult<Response> {
    let list = s.db.call(|c| wf::list_labels(c)).await?;
    Ok(reply(&h, &list, |l| tpl::labels(l)))
}

/// `POST /labels/refresh`: IMAP LIST now, then the refreshed list.
pub async fn labels_refresh(State(s): State<AppState>, h: HeaderMap) -> AppResult<Response> {
    imap_call(&s, |ack| ImapCommand::ListLabels { ack }).await?;
    let list = s.db.call(|c| wf::list_labels(c)).await?;
    Ok(changed(&h, &list, |l| tpl::labels(l)))
}

#[derive(Deserialize)]
pub struct LabelQuery {
    label: String,
}

/// `GET /labels/threads?label=`: threads carrying a label.
pub async fn label_threads(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<LabelQuery>,
) -> AppResult<Response> {
    let label = q.label.clone();
    let list =
        s.db.call(move |c| wf::label_threads(c, &label, PAGE))
            .await?;
    Ok(reply(&h, &list, |l| tpl::label_threads(&q.label, l)))
}

#[derive(Serialize)]
pub struct ThreadLabels {
    gm_thrid: i64,
    labels: Vec<String>,
    /// Every known label (for an "add label" picker).
    available: Vec<String>,
}

async fn load_thread_labels(s: &AppState, id: i64) -> AppResult<ThreadLabels> {
    s.db.call(move |c| {
        if crate::db::threads::get_thread(c, id)?.is_none() {
            return Ok(None);
        }
        Ok(Some(ThreadLabels {
            gm_thrid: id,
            labels: wf::thread_labels(c, id)?,
            available: wf::list_labels(c)?.into_iter().map(|l| l.name).collect(),
        }))
    })
    .await?
    .ok_or_else(|| AppError::not_found("thread not found"))
}

/// `GET /threads/:id/labels`.
pub async fn thread_labels(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    let t = load_thread_labels(&s, id).await?;
    Ok(reply(&h, &t, |t| {
        tpl::thread_labels(t.gm_thrid, &t.labels, &t.available)
    }))
}

#[derive(Deserialize)]
pub struct LabelForm {
    label: String,
    /// `add` (default) | `remove`.
    #[serde(default)]
    op: String,
}

/// `POST /threads/:id/labels` (`label`, `op=add|remove`): label every message of the
/// thread in Gmail (label created if missing).
pub async fn edit_thread_labels(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<LabelForm>,
) -> AppResult<Response> {
    let label = check_label(&f.label)?;
    let mut eff = Effects::default();
    match f.op.as_str() {
        "" | "add" => eff.add_labels.push(label),
        "remove" => eff.remove_labels.push(label),
        o => return Err(AppError::bad(format!("unknown op `{o}`"))),
    }
    let r = apply_bulk(&s, vec![id], eff).await?;
    if r.threads == 0 {
        return Err(AppError::not_found("thread not found"));
    }
    let t = load_thread_labels(&s, id).await?;
    Ok(changed(&h, &t, |t| {
        tpl::thread_labels(t.gm_thrid, &t.labels, &t.available)
    }))
}

// ---- spam -----------------------------------------------------------------------------------

/// `GET /spam`: last fetched spam snapshot (never mixed into containers).
pub async fn spam(State(s): State<AppState>, h: HeaderMap) -> AppResult<Response> {
    let list = s.db.call(|c| wf::list_spam(c)).await?;
    Ok(reply(&h, &list, |l| tpl::spam(l)))
}

/// `POST /spam/refresh`: fetch the newest `[workflow] spam_limit` spam messages.
pub async fn spam_refresh(State(s): State<AppState>, h: HeaderMap) -> AppResult<Response> {
    let limit = s.cfg.workflow.spam_limit;
    imap_call(&s, |ack| ImapCommand::FetchSpam { limit, ack }).await?;
    let list = s.db.call(|c| wf::list_spam(c)).await?;
    Ok(changed(&h, &list, |l| tpl::spam(l)))
}

async fn spam_act(s: &AppState, h: &HeaderMap, id: i64, action: SpamAction) -> AppResult<Response> {
    spam_core(s, id, action).await?;
    let list = s.db.call(|c| wf::list_spam(c)).await?;
    Ok(changed(h, &list, |l| tpl::spam(l)))
}

/// Act on one message of the spam snapshot in Gmail (waits for the IMAP worker).
pub(crate) async fn spam_core(s: &AppState, id: i64, action: SpamAction) -> AppResult<()> {
    if s.db.call(move |c| wf::get_spam(c, id)).await?.is_none() {
        return Err(AppError::not_found("spam message not found"));
    }
    imap_call(s, |ack| ImapCommand::Spam {
        gm_msgid: id,
        action,
        ack,
    })
    .await
}

/// `POST /spam/:gm_msgid/not-spam`: move to INBOX (ingested by the next sync).
pub async fn spam_not_spam(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    spam_act(&s, &h, id, SpamAction::NotSpam).await
}

/// `POST /spam/:gm_msgid/delete`: move to Trash.
pub async fn spam_delete(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    spam_act(&s, &h, id, SpamAction::Delete).await
}

// ---- smart rules ----------------------------------------------------------------------------

/// Form body for create / update / dry-run. `conditions` / `actions` are JSON
/// (shapes in docs/workflow-api.md).
#[derive(Deserialize)]
pub struct RuleForm {
    #[serde(default)]
    name: String,
    /// Absent = enabled (checkbox semantics need `enabled=false` to disable).
    enabled: Option<String>,
    conditions: String,
    #[serde(default)]
    actions: String,
}

impl RuleForm {
    fn parse(&self) -> AppResult<RuleInput> {
        let conditions: Conditions = serde_json::from_str(&self.conditions)
            .map_err(|e| AppError::bad(format!("conditions: {e}")))?;
        let actions: Vec<Action> = if self.actions.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str(&self.actions)
                .map_err(|e| AppError::bad(format!("actions: {e}")))?
        };
        Ok(RuleInput {
            name: self.name.clone(),
            enabled: match &self.enabled {
                Some(v) => bool_field(v)?,
                None => true,
            },
            conditions,
            actions,
        })
    }
}

pub(crate) fn rule_err(e: RuleError) -> AppError {
    match e {
        RuleError::Invalid(m) => AppError(StatusCode::UNPROCESSABLE_ENTITY, m),
        RuleError::Db(e) => e.into(),
    }
}

/// `GET /smart-rules`.
pub async fn rules_list(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<RulesQuery>,
) -> AppResult<Response> {
    if let Some(thrid) = q.thread {
        // "Create rule from this email": the editor opens with candidates from the thread.
        let cfg = std::sync::Arc::clone(&s.cfg);
        let facts =
            s.db.call(move |c| smart_rules::mail_facts(c, &cfg, thrid))
                .await?
                .ok_or_else(|| AppError::not_found("thread not found"))?;
        let sender = match (facts.from_name.trim(), facts.from_addr.as_str()) {
            ("", a) => a.to_string(),
            (n, a) => format!("{n} <{a}>"),
        };
        let data = serde_json::json!({
            "thread": thrid,
            "sender": sender,
            "candidates": smart::mail_candidates(&facts),
            "actions": [{"type": "add_label", "label": ""}, {"type": "archive"}],
        });
        if wants_json(&h) {
            return Ok(axum::Json(data).into_response());
        }
        let list = s.db.call(|c| smart_rules::list(c)).await?;
        return Ok(tpl::smart_rules(&list, Some(&data.to_string())).into_response());
    }
    let list = s.db.call(|c| smart_rules::list(c)).await?;
    Ok(reply(&h, &list, |l| tpl::smart_rules(l, None)))
}

/// Query of `GET /smart-rules`.
#[derive(Debug, Deserialize)]
pub struct RulesQuery {
    thread: Option<i64>,
}

/// `POST /smart-rules`: create (appended last).
pub async fn rule_create(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<RuleForm>,
) -> AppResult<Response> {
    let input = f.parse()?;
    let rule =
        s.db.call(move |c| Ok(smart_rules::create(c, &input)))
            .await?
            .map_err(rule_err)?;
    let mut r = changed(&h, &rule, tpl::smart_rule);
    *r.status_mut() = StatusCode::CREATED;
    Ok(r)
}

/// `GET /smart-rules/:id`.
pub async fn rule_get(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    let rule =
        s.db.call(move |c| smart_rules::get(c, id))
            .await?
            .ok_or_else(|| AppError::not_found("rule not found"))?;
    Ok(reply(&h, &rule, tpl::smart_rule))
}

/// `POST|PUT /smart-rules/:id`: replace name / enabled / conditions / actions.
pub async fn rule_update(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<RuleForm>,
) -> AppResult<Response> {
    let input = f.parse()?;
    let rule =
        s.db.call(move |c| Ok(smart_rules::update(c, id, &input)))
            .await?
            .map_err(rule_err)?
            .ok_or_else(|| AppError::not_found("rule not found"))?;
    Ok(changed(&h, &rule, tpl::smart_rule))
}

/// `DELETE /smart-rules/:id`: returns the remaining list.
pub async fn rule_delete(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    let (deleted, list) =
        s.db.call(move |c| Ok((smart_rules::delete(c, id)?, smart_rules::list(c)?)))
            .await?;
    if !deleted {
        return Err(AppError::not_found("rule not found"));
    }
    Ok(changed(&h, &list, |l| tpl::smart_rules(l, None)))
}

/// `POST /smart-rules/:id/enabled` (`value=true|false`).
pub async fn rule_enabled(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<ValueForm>,
) -> AppResult<Response> {
    let on = bool_field(&f.value)?;
    let rule =
        s.db.call(move |c| {
            if !smart_rules::set_enabled(c, id, on)? {
                return Ok(None);
            }
            smart_rules::get(c, id)
        })
        .await?
        .ok_or_else(|| AppError::not_found("rule not found"))?;
    Ok(changed(&h, &rule, tpl::smart_rule))
}

#[derive(Deserialize)]
pub struct PositionForm {
    position: i64,
}

/// `POST /smart-rules/:id/position` (`position`, 1-based): returns the reordered list.
pub async fn rule_position(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<PositionForm>,
) -> AppResult<Response> {
    let (moved, list) =
        s.db.call(move |c| {
            Ok((
                smart_rules::move_to(c, id, f.position)?,
                smart_rules::list(c)?,
            ))
        })
        .await?;
    if !moved {
        return Err(AppError::not_found("rule not found"));
    }
    Ok(changed(&h, &list, |l| tpl::smart_rules(l, None)))
}

/// Result of a dry run / apply.
#[derive(Debug, Serialize)]
pub struct ApplyResult {
    pub dry_run: bool,
    pub matched: usize,
    pub changed: usize,
    /// Every matching thread (`gm_thrid`), in match order.
    pub threads: Vec<i64>,
    /// Up to 20 matching threads.
    pub sample: Vec<wf::ThreadInfo>,
}

pub(crate) async fn run_rule(
    s: &AppState,
    rule: smart::CompiledRule,
    dry_run: bool,
) -> AppResult<ApplyResult> {
    let cfg = std::sync::Arc::clone(&s.cfg);
    let (report, sample) =
        s.db.call(move |c| {
            let report = smart_rules::apply_to_existing(c, &cfg, &rule, dry_run)?;
            let mut sample = Vec::new();
            for id in report.matched.iter().take(20) {
                sample.extend(wf::thread_info(c, *id)?);
            }
            sample.sort_by_key(|t| std::cmp::Reverse(t.thread.last_message_at));
            DbResult::Ok((report, sample))
        })
        .await
        .map_err(|e| {
            if dry_run {
                AppError::from(e)
            } else {
                queue_failed(e)
            }
        })?;
    if !dry_run {
        // `apply_to_existing` stored the Gmail rows in its transaction.
        if !report.ops.is_empty() {
            let _ = s.imap_tx.try_send(ImapCommand::Wake);
        }
        notify(s, &report.changed);
    }
    Ok(ApplyResult {
        dry_run,
        matched: report.matched.len(),
        changed: report.changed.len(),
        threads: report.matched.clone(),
        sample,
    })
}

/// `POST /smart-rules/dry-run`: count stored threads an unsaved rule would match.
pub async fn rule_dry_run(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<RuleForm>,
) -> AppResult<Response> {
    let mut input = f.parse()?;
    if input.actions.is_empty() {
        // Matching does not depend on actions; any placeholder validates.
        input.actions.push(Action::MarkRead);
    }
    let rule = smart::compile(0, &input.conditions, &input.actions)
        .map_err(|m| AppError(StatusCode::UNPROCESSABLE_ENTITY, m))?;
    let r = run_rule(&s, rule, true).await?;
    Ok(reply(&h, &r, tpl::apply_result))
}

#[derive(Deserialize)]
pub struct ApplyForm {
    #[serde(default)]
    dry_run: String,
}

/// `POST /smart-rules/:id/apply` (`dry_run=1` to only count): run a saved rule over
/// stored mail (enabled or not) and mirror the changes to Gmail.
pub async fn rule_apply(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<ApplyForm>,
) -> AppResult<Response> {
    let dry_run = bool_field(&f.dry_run)?;
    let rule =
        s.db.call(move |c| smart_rules::get(c, id))
            .await?
            .ok_or_else(|| AppError::not_found("rule not found"))?;
    let compiled = smart::compile(rule.id, &rule.conditions, &rule.actions)
        .map_err(|m| AppError(StatusCode::UNPROCESSABLE_ENTITY, m))?;
    let r = run_rule(&s, compiled, dry_run).await?;
    if dry_run {
        Ok(reply(&h, &r, tpl::apply_result))
    } else {
        Ok(changed(&h, &r, tpl::apply_result))
    }
}
