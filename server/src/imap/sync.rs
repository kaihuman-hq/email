//! Task 1: backfill + delta sync + IDLE loop + `ImapCommand` consumer.
//!
//! Flow per connection: SELECT (CONDSTORE) All Mail → backfill (first run or
//! UIDVALIDITY reset) or delta by `last_uid` + `CHANGEDSINCE` flag refresh → loop
//! { run queued commands → IDLE until server data, timeout or a command }.
//! Label / flag mutations live in the durable `imap_queue` table (v20 WP-B): rows are merged
//! into UID-set STOREs, deleted on OK, backed off on NO / BAD and parked after 5 tries.
//! Commands are also serviced between FETCH chunks, so a long backfill does not
//! starve APPENDs and label moves. I/O / connection errors drop the connection and
//! reconnect with exponential backoff (queued rows stay).

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use rusqlite::Connection;
use tokio::sync::{mpsc, oneshot};

use super::client::{self, FETCH_FLAGS, FETCH_FULL, FetchedMessage, ImapClient, ImapSession};
use super::draft_mime;
use super::labels::{INBOX, is_inbox};
use super::{ImapCommand, Mailboxes, MoveDest, SpamAction, parse};
use crate::config::Config;
use crate::db::threads::{self, NewMessage, SyncState};
use crate::db::workflow::{self as wf, GmailOp};
use crate::db::{Container, DbResult, now_unix, smart_rules, thread_state};
use crate::db::{att_repair, gmail_drafts, imap_jobs, imap_queue, size_labels};
use crate::triage::rules::decide;
use crate::web::{AppState, UiEvent};
use crate::workflow::Facts;
use crate::workflow::smart::{self, CompiledRule, RuleInput};

/// UIDs per FETCH during backfill/delta (bounds memory: full RFC 822 bodies).
const FETCH_CHUNK: usize = 50;
/// Messages refetched per pass by the attachment repair.
const ATT_REPAIR_BATCH: usize = 10;
/// Max messages hydrated per deep search.
const SEARCH_LIMIT: usize = 100;
const BACKOFF_MAX: Duration = Duration::from_secs(300);
/// Queue rows read per pass (merged into a few STOREs).
const QUEUE_BATCH: usize = 5000;

/// Liveness timings of the worker (tests shrink them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// IDLE is re-issued after this long (a silent server is noticed at the DONE).
    pub idle: Duration,
    /// Wait for the answer to `DONE`; none → reconnect.
    pub done: Duration,
    /// First reconnect delay (doubles up to 5 min).
    pub backoff_min: Duration,
    /// Connect + TLS + greeting + LOGIN.
    pub login: Duration,
    /// Any other command (LIST, SELECT, SEARCH, STORE, MOVE, CREATE, flag FETCH, IDLE start).
    pub command: Duration,
    /// One body FETCH chunk, an APPEND, a whole request / reply command that fetches bodies.
    pub fetch: Duration,
    /// Seconds a draft sits unchanged before its Gmail copy is written.
    pub draft_quiet: i64,
    /// Seconds between looks for mirrored drafts that vanished from Gmail.
    pub draft_check: i64,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(9 * 60),
            done: Duration::from_secs(30),
            backoff_min: Duration::from_secs(1),
            login: Duration::from_secs(30),
            command: Duration::from_secs(60),
            fetch: Duration::from_secs(300),
            draft_quiet: gmail_drafts::QUIET_SECS,
            draft_check: DRAFT_CHECK_SECS,
        }
    }
}

/// Which [`Timing`] bound an IMAP step runs under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    Login,
    Command,
    Fetch,
}

impl Timing {
    fn limit(&self, kind: Bound) -> Duration {
        match kind {
            Bound::Login => self.login,
            Bound::Command => self.command,
            Bound::Fetch => self.fetch,
        }
    }
}

/// Run one IMAP step under its bound. Expiry is an `io::ErrorKind::TimedOut` error, which
/// [`is_connection_error`] treats as connection-level: the session is dropped and rebuilt.
pub async fn bounded<T>(
    timing: Timing,
    kind: Bound,
    fut: impl std::future::Future<Output = anyhow::Result<T>>,
) -> anyhow::Result<T> {
    let limit = timing.limit(kind);
    match tokio::time::timeout(limit, fut).await {
        Ok(r) => r,
        Err(_) => Err(anyhow::Error::new(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("IMAP {kind:?} step timed out after {limit:?}"),
        ))),
    }
}

/// True when `e` is an expired [`bounded`] step.
pub fn is_timeout(e: &anyhow::Error) -> bool {
    e.chain().any(|c| {
        c.downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::TimedOut)
    })
}

/// `app_kv` key of the backfill marker (`{"done":bool,"stored":n}`; absent = ready).
pub const BACKFILL_KEY: &str = "backfill";

/// Backfill progress, read by the first-run empty states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Backfill {
    /// The backfill finished (or none ran).
    pub done: bool,
    /// Messages ingested by the backfill so far.
    pub stored: i64,
}

/// The stored backfill marker; `None` = never written (treat as ready). An unreadable value
/// reads as `None`.
pub fn read_backfill(conn: &Connection) -> DbResult<Option<Backfill>> {
    use rusqlite::OptionalExtension;
    let v: Option<String> = conn
        .query_row(
            "SELECT value FROM app_kv WHERE key = ?1",
            [BACKFILL_KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(v.and_then(|v| serde_json::from_str(&v).ok()))
}

/// Write the backfill marker.
pub fn write_backfill(conn: &Connection, b: Backfill) -> DbResult<()> {
    conn.execute(
        "INSERT INTO app_kv (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![BACKFILL_KEY, serde_json::to_string(&b)?],
    )?;
    Ok(())
}

/// Production entry: Gmail over TLS with the default [`Timing`].
pub async fn run_sync(state: AppState, rx: mpsc::Receiver<ImapCommand>) {
    let client = ImapClient::new(&state.cfg.gmail);
    run_sync_with(state, rx, client, Timing::default()).await
}

/// Start repairs, connect IMAP, regroup stacks in the background, then sync forever.
pub async fn run_sync_with(
    state: AppState,
    mut rx: mpsc::Receiver<ImapCommand>,
    client: ImapClient,
    timing: Timing,
) {
    let cfg = std::sync::Arc::clone(&state.cfg);
    match state
        .db
        .call(move |c| crate::triage::repair::repair_inbox_triage(c, &cfg))
        .await
    {
        Ok(0) => {}
        Ok(n) => tracing::info!(threads = n, "re-triaged Inbox threads stored as done"),
        Err(e) => tracing::error!(error = %e, "inbox triage repair failed"),
    }
    let cfg = std::sync::Arc::clone(&state.cfg);
    match state.db.call(move |c| wf::backfill(c, &cfg)).await {
        Ok(flagged) => tracing::info!(flagged, "workflow backfill done"),
        Err(e) => tracing::error!(error = %e, "workflow backfill failed"),
    }
    let migrated = state
        .db
        .call(|c| {
            Ok(smart_rules::migrate_stack_keys(c)
                .inspect_err(|e| tracing::warn!(error = %e, "stack rule migration failed"))
                .unwrap_or(0))
        })
        .await;
    if let Ok(n @ 1..) = migrated {
        tracing::info!(n, "stack rules moved to new keys");
    }
    // IMAP first; stacks are regrouped in short batches beside it.
    tokio::spawn(regroup(state.clone()));
    let mut pending: VecDeque<ImapCommand> = VecDeque::new();
    let mut backoff = timing.backoff_min;
    loop {
        let result = match state.cfg.gmail_app_password() {
            Ok(pw) => {
                session_loop(
                    &state,
                    &client,
                    &pw,
                    &mut rx,
                    &mut pending,
                    &mut backoff,
                    timing,
                )
                .await
            }
            Err(e) => Err(anyhow::anyhow!(e)),
        };
        match result {
            Ok(()) => {
                tracing::info!("IMAP command channel closed; sync worker exiting");
                return;
            }
            Err(e) => {
                tracing::warn!(error = %format!("{e:#}"), ?backoff, "IMAP session failed; reconnecting")
            }
        }
        if !offline_wait(&state, backoff, &mut rx, &mut pending).await {
            return;
        }
        backoff = (backoff * 2).min(BACKOFF_MAX);
    }
}

/// Recompute stacks in batches of 500 so neither the web UI nor sync waits on a big mailbox.
async fn regroup(state: AppState) {
    let (mut after, mut regrouped) = (i64::MIN, 0);
    loop {
        let cfg = std::sync::Arc::clone(&state.cfg);
        match state
            .db
            .call(move |c| wf::recompute_groups_batch(c, &cfg, after, 500))
            .await
        {
            Ok((n, Some(last))) => {
                regrouped += n;
                after = last;
            }
            Ok((n, None)) => {
                regrouped += n;
                break;
            }
            Err(e) => {
                tracing::error!(error = %e, "regrouping failed");
                break;
            }
        }
    }
    tracing::info!(regrouped, "stacks recomputed");
}

/// Store label / flag mutations in `imap_queue` (one transaction); keep the rest in
/// `pending`. A failed insert keeps the command in `pending` (run in memory, as before).
async fn absorb(
    state: &AppState,
    cmds: Vec<ImapCommand>,
    pending: &mut VecDeque<ImapCommand>,
) -> anyhow::Result<()> {
    let mut ops = Vec::new();
    for cmd in cmds {
        match cmd.durable() {
            Some(op) => ops.push((op, cmd)),
            None if matches!(cmd, ImapCommand::Wake) => {}
            None => pending.push_back(cmd),
        }
    }
    if ops.is_empty() {
        return Ok(());
    }
    let rows: Vec<GmailOp> = ops.iter().map(|(op, _)| op.clone()).collect();
    let stored = state
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let now = now_unix();
            for op in rows {
                imap_queue::push_gmail_op(&tx, op, now)?;
            }
            tx.commit()?;
            Ok(())
        })
        .await;
    if let Err(e) = stored {
        tracing::error!(error = %e, n = ops.len(), "imap_queue insert failed; running in memory");
        imap_queue::note_memory_only(ops.len() as i64);
        pending.extend(ops.into_iter().map(|(_, cmd)| cmd));
    }
    Ok(())
}

/// Every command waiting on the channel (non-blocking).
fn drain(rx: &mut mpsc::Receiver<ImapCommand>) -> Vec<ImapCommand> {
    let mut out = Vec::new();
    while let Ok(cmd) = rx.try_recv() {
        out.push(cmd);
    }
    out
}

/// Sleep `dur` while accepting commands: label / flag updates go to `imap_queue`,
/// APPENDs and searches fail fast (the outbox retries APPEND; `sent_unarchived`).
/// Returns `false` when the channel closed.
async fn offline_wait(
    state: &AppState,
    dur: Duration,
    rx: &mut mpsc::Receiver<ImapCommand>,
    pending: &mut VecDeque<ImapCommand>,
) -> bool {
    // Commands queued from a failed session: fail the ones that cannot wait.
    for cmd in pending.drain(..) {
        fail_offline(cmd);
    }
    let sleep = tokio::time::sleep(dur);
    tokio::pin!(sleep);
    loop {
        tokio::select! {
            _ = &mut sleep => return true,
            cmd = rx.recv() => match cmd {
                Some(cmd) => {
                    let mut cmds = vec![cmd];
                    cmds.extend(drain(rx));
                    let mut rest = VecDeque::new();
                    let _ = absorb(state, cmds, &mut rest).await;
                    for cmd in rest {
                        fail_offline(cmd);
                    }
                }
                None => return false,
            },
        }
    }
}

/// Answer a request / reply command that arrived while offline.
fn fail_offline(cmd: ImapCommand) {
    match cmd {
        ImapCommand::AppendSent { outbox_id, ack, .. } => {
            tracing::warn!(%outbox_id, "IMAP offline; APPEND failed");
            if let Some(ack) = ack {
                let _ = ack.send(Err(super::IMAP_OFFLINE.into()));
            }
        }
        ImapCommand::SearchRaw { ack, .. } => {
            let _ = ack.send(Err(super::IMAP_OFFLINE.into()));
        }
        ImapCommand::ListLabels { ack } => {
            let _ = ack.send(Err(super::IMAP_OFFLINE.into()));
        }
        ImapCommand::FetchSpam { ack, .. } => {
            let _ = ack.send(Err(super::IMAP_OFFLINE.into()));
        }
        ImapCommand::Spam { ack, .. } | ImapCommand::MoveOut { ack, .. } => {
            let _ = ack.send(Err(super::IMAP_OFFLINE.into()));
        }
        ImapCommand::FetchRaw { ack, .. } => {
            let _ = ack.send(Err(super::IMAP_OFFLINE.into()));
        }
        ImapCommand::SetLabels { .. } | ImapCommand::SetFlags { .. } => {
            tracing::warn!("IMAP offline and imap_queue failing; label change lost");
            // Settled (lost): "Sync problems" must not count it forever.
            imap_queue::memory_only_done(1);
        }
        // The `draft:{key}` row stays; it runs on the next connect.
        ImapCommand::AppendDraft { .. } | ImapCommand::Wake => {}
    }
}

/// One connection's lifetime. `Ok(())` only when the command channel closed.
async fn session_loop(
    state: &AppState,
    client: &ImapClient,
    password: &str,
    rx: &mut mpsc::Receiver<ImapCommand>,
    pending: &mut VecDeque<ImapCommand>,
    backoff: &mut Duration,
    timing: Timing,
) -> anyhow::Result<()> {
    let mut s = bounded(timing, Bound::Login, client.connect(password)).await?;
    let boxes = match bounded(timing, Bound::Command, client::list_mailboxes(&mut s)).await {
        Ok(list) => {
            let labels = super::labels::user_labels(&list);
            if let Err(e) = state
                .db
                .call(move |c| wf::replace_gmail_labels(c, &labels))
                .await
            {
                tracing::warn!(error = %e, "storing Gmail labels failed");
            }
            super::resolve_mailboxes(&list)
        }
        Err(e) if is_timeout(&e) => return Err(e),
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "LIST failed; using default mailbox names");
            Mailboxes::default()
        }
    };
    tracing::info!(all = %boxes.all, sent = %boxes.sent, "resolved Gmail mailboxes");
    let all = boxes.all.clone();
    let select = async { Ok(s.select_condstore(&all).await?) };
    let (condstore, mailbox_modseq, uid_validity) =
        match bounded(timing, Bound::Command, select).await {
            Ok(mb) => (true, mb.highest_modseq, mb.uid_validity.unwrap_or(0)),
            Err(e) if is_timeout(&e) => return Err(e),
            Err(e) => {
                tracing::debug!(error = %e, "SELECT (CONDSTORE) failed; plain SELECT");
                let select = async { Ok(s.select(&all).await?) };
                let mb = bounded(timing, Bound::Command, select).await.inspect_err(
                    |e| tracing::error!(mailbox = %all, error = %e, "SELECT mailbox failed"),
                )?;
                (false, None, mb.uid_validity.unwrap_or(0))
            }
        };
    *backoff = timing.backoff_min;
    tracing::info!(uid_validity, condstore, "IMAP connected");
    let mut sync = Syncer {
        state,
        condstore,
        uid_validity,
        boxes,
        rx,
        pending,
        junk_validity: 0,
        refresh_pending: false,
        timing,
        // The first check waits a full interval: copies APPENDed right after connecting are new.
        drafts_checked: now_unix(),
        size_more: false,
    };
    sync.initial(&mut s, mailbox_modseq).await?;
    // Only a lost connection ends the session here; a refused command is counted and logged.
    if let Err(e) = sync.scan_drafts(&mut s).await {
        if is_connection_error(&e) {
            return Err(e);
        }
        tracing::warn!(error = %e, "Gmail drafts scan failed; sync continues");
        sync.scan_failed().await?;
    }

    loop {
        // 1. Run queued commands (before refresh, so Gmail reflects local moves).
        sync.run_commands(&mut s).await?;
        if std::mem::take(&mut sync.refresh_pending) {
            sync.refresh(&mut s, None).await?;
            sync.run_commands(&mut s).await?;
        }

        // 2. IDLE until the server reports something, a queued row falls due, the
        //    re-issue timer hits, or a command arrives.
        let quiet = timing.draft_quiet;
        let next_due = sync
            .state
            .db
            .call(move |c| {
                let q = imap_queue::next_due_at(c)?;
                // A draft write sends `Wake` (web/draft_routes.rs): IDLE ends, this looks again.
                let d = gmail_drafts::next_due_at(c, quiet)?;
                Ok(match (q, d) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                })
            })
            .await?;
        let mut wait = idle_wait(timing.idle, next_due, now_unix());
        if sync.size_more {
            wait = wait.min(Duration::from_secs(1));
        }
        let mut idle = s.idle();
        bounded(timing, Bound::Command, async { Ok(idle.init().await?) }).await?;
        let (response, cmd) = {
            let (fut, stop) = idle.wait_with_timeout(wait);
            tokio::pin!(fut);
            tokio::select! {
                r = &mut fut => (r, None),
                c = sync.rx.recv() => {
                    drop(stop);
                    (fut.await, Some(c))
                }
            }
        };
        // Keep a received command even if IDLE teardown fails (stored before DONE).
        let closed = match cmd {
            Some(Some(cmd)) => {
                let mut cmds = vec![cmd];
                cmds.extend(drain(sync.rx));
                absorb(sync.state, cmds, sync.pending).await?;
                false
            }
            Some(None) => true,
            None => false,
        };
        let response = response?;
        // A server that stopped answering (half-open socket) is noticed here.
        s = match tokio::time::timeout(timing.done, idle.done()).await {
            Ok(r) => r?,
            Err(_) => anyhow::bail!("no answer to IDLE DONE within {:?}", timing.done),
        };
        if closed {
            let _ = bounded(timing, Bound::Command, async { Ok(s.logout().await?) }).await;
            return Ok(());
        }
        if !matches!(
            response,
            async_imap::extensions::idle::IdleResponse::ManualInterrupt
        ) {
            // Run queued commands first, then pull server changes.
            sync.run_commands(&mut s).await?;
            sync.refresh(&mut s, None).await?;
        }
    }
}

/// Size backfill: UIDs per `UID FETCH (RFC822.SIZE)` and batches per loop pass.
const SIZE_BATCH: usize = client::STORE_CHUNK;
const SIZE_BATCHES_PER_PASS: usize = 5;
/// Threads relabeled per loop pass (their rows share STOREs in `run_queue`).
const SIZE_RECONCILE_LIMIT: usize = 500;

/// How long to IDLE: the re-issue period, cut short when a backed-off queue row falls due.
pub fn idle_wait(idle: Duration, next_due: Option<i64>, now: i64) -> Duration {
    match next_due {
        Some(at) => idle.min(Duration::from_secs(at.saturating_sub(now).max(1) as u64)),
        None => idle,
    }
}

/// True for errors that mean the session is unusable (I/O, lost connection,
/// unparseable stream). Tagged NO/BAD and local validation failures are not.
pub fn is_connection_error(e: &anyhow::Error) -> bool {
    use async_imap::error::Error as E;
    e.chain().any(|c| {
        if let Some(ie) = c.downcast_ref::<E>() {
            matches!(ie, E::Io(_) | E::ConnectionLost | E::Parse(_))
        } else {
            c.is::<std::io::Error>()
        }
    })
}

/// UIDs of `uids` that `fetched` (a `UID FETCH (X-GM-THRID)`) shows still in All Mail and
/// still in thread `gm_thrid`, sorted.
fn thread_uids_present(fetched: &[FetchedMessage], uids: &[u32], gm_thrid: i64) -> Vec<u32> {
    let mut out: Vec<u32> = fetched
        .iter()
        .filter(|m| m.gm_thrid as i64 == gm_thrid && uids.contains(&m.uid))
        .map(|m| m.uid)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// `UID SEARCH` key matching an already-archived sent copy of `message_id`
/// (searched in All Mail, restricted to Gmail's `\Sent` label). `None` when the
/// id cannot be searched safely (empty, non-ASCII, CR/LF).
pub fn sent_copy_query(message_id: &str) -> Option<String> {
    let id = message_id.trim();
    if id.is_empty() || !id.is_ascii() || id.contains(['\r', '\n']) {
        return None;
    }
    Some(format!(
        "HEADER Message-ID {} X-GM-LABELS \\Sent",
        client::quote(id)
    ))
}

/// Default for [`Timing::draft_check`].
const DRAFT_CHECK_SECS: i64 = 300;
/// `app_kv` key set once the one-time scan for old Gmail drafts has run.
const DRAFTS_SCAN_KEY: &str = "drafts_scan_v1";
/// Unfinished scans before the marker is set anyway.
const DRAFTS_SCAN_TRIES: i64 = 3;
/// Newest drafts the one-time scan imports (fetched `FETCH_CHUNK` at a time); a safety bound.
const DRAFTS_SCAN_MAX: usize = 5000;
/// Mirrored copies looked up per check.
const DRAFT_CHECK_MAX: usize = 20;

/// `UID SEARCH` key for a mirrored draft that must still be a draft in Gmail; `None` when the
/// id is unsafe.
pub fn draft_alive_query(message_id: &str) -> Option<String> {
    draft_copy_query(message_id).map(|q| format!("{q} DRAFT"))
}

/// `UID SEARCH` key for the Gmail copy of a mirrored draft; `None` when the id is unsafe.
pub fn draft_copy_query(message_id: &str) -> Option<String> {
    let id = message_id.trim();
    if id.is_empty() || !id.is_ascii() || id.contains(['\r', '\n']) {
        return None;
    }
    Some(format!("HEADER Message-ID {}", client::quote(id)))
}

/// An APPEND whose caller stopped waiting (ack timed out): running it later
/// would race the outbox's own APPEND retry and archive a duplicate copy.
/// The same holds for a thread move: the caller already released it for a later retry.
pub fn is_abandoned(cmd: &ImapCommand) -> bool {
    match cmd {
        ImapCommand::AppendSent { ack: Some(ack), .. } => ack.is_closed(),
        ImapCommand::MoveOut { ack, .. } => ack.is_closed(),
        ImapCommand::FetchRaw { ack, .. } => ack.is_closed(),
        _ => false,
    }
}

type CmdError = (anyhow::Error, Option<ImapCommand>);

/// `imap_jobs` rows run per pass.
const JOBS_BATCH: usize = 16;

/// The write-ahead key of a channel request ([`imap_jobs::Job::key`]).
fn job_key(cmd: &ImapCommand) -> Option<String> {
    match cmd {
        ImapCommand::MoveOut { gm_thrid, .. } => Some(format!("move:{gm_thrid}")),
        ImapCommand::AppendSent { outbox_id, .. } => Some(format!("append:{outbox_id}")),
        ImapCommand::AppendDraft { key, .. } => Some(format!("draft:{key}")),
        _ => None,
    }
}

/// The channel command for a stored job, with an ack whose receiver the caller keeps.
/// `None` for label jobs: they run in [`Syncer::run_label_jobs`], never as channel commands.
fn job_command(
    row: imap_jobs::Stored,
) -> Option<(ImapCommand, oneshot::Receiver<Result<(), String>>)> {
    let (tx, rx) = oneshot::channel();
    let cmd = match row.job {
        imap_jobs::Job::MoveOut {
            gm_thrid,
            uids,
            dest,
        } => ImapCommand::MoveOut {
            gm_thrid,
            uids,
            dest,
            ack: tx,
        },
        imap_jobs::Job::AppendSent {
            outbox_id,
            message_id,
        } => ImapCommand::AppendSent {
            raw: row.raw.unwrap_or_default(),
            outbox_id,
            message_id,
            ack: Some(tx),
        },
        imap_jobs::Job::AppendDraft {
            key,
            rev,
            message_id,
        } => ImapCommand::AppendDraft {
            raw: row.raw.unwrap_or_default(),
            key,
            rev,
            message_id,
        },
        imap_jobs::Job::CreateLabel { .. }
        | imap_jobs::Job::RenameLabel { .. }
        | imap_jobs::Job::DeleteLabel { .. }
        | imap_jobs::Job::MergeLabel { .. } => return None,
    };
    Some((cmd, rx))
}

struct Syncer<'a> {
    state: &'a AppState,
    condstore: bool,
    uid_validity: u32,
    boxes: Mailboxes,
    rx: &'a mut mpsc::Receiver<ImapCommand>,
    pending: &'a mut VecDeque<ImapCommand>,
    /// UIDVALIDITY of the spam mailbox at its last SELECT / EXAMINE.
    junk_validity: u32,
    /// Pull server changes before the next IDLE (set after visiting the spam mailbox).
    refresh_pending: bool,
    /// Bounds of each IMAP step ([`bounded`]).
    timing: Timing,
    /// Unix time of the last look for vanished Gmail drafts (0 = none yet).
    drafts_checked: i64,
    /// The size backfill has more rows: IDLE only briefly so it keeps going.
    size_more: bool,
}

/// What a request / reply command's ack gets for a failure: [`super::IMAP_OFFLINE`] when the
/// step timed out (the session is being rebuilt), else the error text.
fn ack_text(e: &anyhow::Error) -> String {
    if is_timeout(e) {
        super::IMAP_OFFLINE.into()
    } else {
        format!("{e:#}")
    }
}

impl Syncer<'_> {
    /// Store channel commands, run due `imap_queue` rows (merged), then the request /
    /// reply commands. Errors only on connection-level failures (queued rows stay).
    async fn run_commands(&mut self, s: &mut ImapSession) -> anyhow::Result<()> {
        let cmds = drain(self.rx);
        absorb(self.state, cmds, self.pending).await?;
        // Label jobs first: no STORE may name a label Gmail does not know yet.
        self.run_label_jobs(s).await?;
        self.size_pass(s).await?;
        self.att_repair_pass(s).await?;
        // Feed / Records mail from before zero round 2 leaves the Gmail inbox (one-time).
        self.state
            .db
            .call(|c| crate::db::inbox_out::pass(c, now_unix(), 200))
            .await?;
        self.run_queue(s).await?;
        self.run_jobs(s).await?;
        self.run_drafts(s).await?;
        while let Some(cmd) = self.pending.pop_front() {
            if let Err((e, retry)) = self.execute(s, cmd).await {
                if let Some(cmd) = retry {
                    self.pending.push_front(cmd);
                }
                return Err(e);
            }
        }
        Ok(())
    }

    /// Size labels (migration 042): fill missing `messages.size` with `UID FETCH (RFC822.SIZE)`
    /// in a few small batches per pass (resumable: `app_kv` `size_backfill`), then queue the
    /// size label changes of due threads. A refused FETCH skips its batch; connection errors
    /// propagate.
    async fn size_pass(&mut self, s: &mut ImapSession) -> anyhow::Result<()> {
        self.size_more = false;
        for _ in 0..SIZE_BATCHES_PER_PASS {
            let batch = self
                .state
                .db
                .call(|c| size_labels::backfill_batch(c, SIZE_BATCH))
                .await?;
            let Some(last) = batch.last().map(|b| b.0) else {
                break;
            };
            let uids: Vec<u32> = batch.iter().map(|b| b.1).collect();
            let set = client::uid_set(&uids);
            let fetch = client::uid_fetch_sizes(s, &set);
            let sizes = match bounded(self.timing, Bound::Fetch, fetch).await {
                Ok(v) => v,
                Err(e) if is_connection_error(&e) || is_timeout(&e) => return Err(e),
                Err(e) => {
                    tracing::warn!(error = %format!("{e:#}"), "size backfill batch refused; skipped");
                    Vec::new()
                }
            };
            self.state
                .db
                .call(move |c| size_labels::record_sizes(c, &sizes, last))
                .await?;
            self.size_more = true;
        }
        let n = self
            .state
            .db
            .call(|c| size_labels::reconcile(c, now_unix(), SIZE_RECONCILE_LIMIT))
            .await?;
        if n > 0 {
            tracing::info!(threads = n, "size labels queued");
            // More due threads may remain: come back soon.
            self.size_more |= n == SIZE_RECONCILE_LIMIT;
        }
        Ok(())
    }

    /// One-time attachment repair (`db::att_repair`): search `has:attachment` once, then
    /// refetch a few stored-without-attachments hits per pass and store the new parse. A
    /// refused search ends the repair; a refused fetch skips its batch.
    async fn att_repair_pass(&mut self, s: &mut ImapSession) -> anyhow::Result<()> {
        let st = self.state.db.call(|c| att_repair::read(c)).await?;
        if st.done {
            return Ok(());
        }
        if st.pending.is_none() {
            let search = client::search_raw(s, "has:attachment");
            match bounded(self.timing, Bound::Command, search).await {
                Ok(hits) => {
                    let n = self
                        .state
                        .db
                        .call(move |c| att_repair::set_candidates(c, &hits))
                        .await?;
                    tracing::info!(messages = n, "attachment repair queued");
                }
                Err(e) if is_connection_error(&e) || is_timeout(&e) => return Err(e),
                Err(e) => {
                    tracing::warn!(error = %format!("{e:#}"), "attachment repair search refused");
                    self.state.db.call(|c| att_repair::finish(c)).await?;
                    return Ok(());
                }
            }
        }
        let batch = self
            .state
            .db
            .call(|c| att_repair::next_batch(c, ATT_REPAIR_BATCH))
            .await?;
        if batch.is_empty() {
            return Ok(());
        }
        let fetch = client::uid_fetch_capped(s, &batch, FETCH_FULL);
        let fetched = match bounded(self.timing, Bound::Fetch, fetch).await {
            Ok(v) => v,
            Err(e) if is_connection_error(&e) || is_timeout(&e) => return Err(e),
            Err(e) => {
                tracing::warn!(error = %format!("{e:#}"), "attachment repair fetch refused; skipped");
                Vec::new()
            }
        };
        let parsed: Vec<(i64, parse::ParsedMessage)> = fetched
            .iter()
            .filter_map(|f| Some((f.gm_msgid as i64, f.raw.as_deref().and_then(parse::parse)?)))
            .collect();
        self.state
            .db
            .call(move |c| {
                for (id, p) in &parsed {
                    att_repair::apply(c, *id, p)?;
                }
                att_repair::handled(c, &batch)
            })
            .await?;
        self.size_more = true;
        Ok(())
    }

    /// Mirror due server drafts to Gmail Drafts (APPEND) and trash replaced copies. Small cap
    /// per pass, never part of sending. NO / BAD back off per job; connection errors propagate.
    async fn run_drafts(&mut self, s: &mut ImapSession) -> anyhow::Result<()> {
        let quiet = self.timing.draft_quiet;
        let jobs = self
            .state
            .db
            .call(move |c| {
                let now = now_unix();
                gmail_drafts::retire_emptied(c, now, quiet)?;
                gmail_drafts::due(c, now, quiet)
            })
            .await?;
        for job in jobs {
            match job {
                gmail_drafts::Job::Append {
                    key,
                    rev,
                    body,
                    fields,
                } => {
                    let cfg = std::sync::Arc::clone(&self.state.cfg);
                    let k = key.clone();
                    let built = self
                        .state
                        .db
                        .call(move |c| draft_mime::build(c, &cfg, &k, &body, &fields))
                        .await;
                    let (mid, raw) = match built {
                        Ok(v) => v,
                        Err(e) => {
                            // A bad draft must not end the IMAP session: back it off, go on.
                            tracing::warn!(%key, error = %e, "draft MIME build failed");
                            let (k, err) = (key.clone(), e.to_string());
                            self.state
                                .db
                                .call(move |c| gmail_drafts::failed_append(c, &k, now_unix(), &err))
                                .await?;
                            continue;
                        }
                    };
                    // Write-ahead: the row (with the MIME) exists before the APPEND, so a crash
                    // after Gmail's OK re-runs it, finds the copy and does not duplicate it.
                    let job = imap_jobs::Job::AppendDraft {
                        key: key.clone(),
                        rev,
                        message_id: mid.clone(),
                    };
                    let stored = raw.clone();
                    self.state
                        .db
                        .call(move |c| imap_jobs::put(c, &job, Some(&stored), now_unix()))
                        .await?;
                    let cmd = ImapCommand::AppendDraft {
                        raw,
                        key,
                        rev,
                        message_id: mid,
                    };
                    if let Err((e, _)) = self.execute(s, cmd).await {
                        return Err(e);
                    }
                }
                gmail_drafts::Job::Trash { message_id } => {
                    let r =
                        bounded(self.timing, Bound::Command, self.trash_copy(s, &message_id)).await;
                    match r {
                        Ok(()) => {
                            self.state
                                .db
                                .call(move |c| gmail_drafts::trashed(c, &message_id))
                                .await?;
                        }
                        Err(e) if is_connection_error(&e) => return Err(e),
                        Err(e) => {
                            tracing::warn!(error = %e, "draft trash refused");
                            self.state
                                .db
                                .call(move |c| {
                                    gmail_drafts::failed_trash(c, &message_id, now_unix())
                                })
                                .await?;
                        }
                    }
                }
            }
        }
        self.check_vanished(s).await
    }

    /// At most every `draft_check` seconds: a mirrored copy no longer in Gmail as a draft (sent
    /// or deleted there) takes the local draft with it unless it was edited here since.
    async fn check_vanished(&mut self, s: &mut ImapSession) -> anyhow::Result<()> {
        let now = now_unix();
        if now - self.drafts_checked < self.timing.draft_check {
            return Ok(());
        }
        let cands = self
            .state
            .db
            .call(move |c| gmail_drafts::check_candidates(c, now, DRAFT_CHECK_MAX))
            .await?;
        self.drafts_checked = now;
        for (key, message_id) in cands {
            let Some(q) = draft_alive_query(&message_id) else {
                continue;
            };
            match bounded(
                self.timing,
                Bound::Command,
                client::uid_search_checked(s, &q),
            )
            .await
            {
                Ok(uids) if uids.is_empty() => {
                    let out = self
                        .state
                        .db
                        .call(move |c| Ok((gmail_drafts::vanished(c, &key, &message_id)?, key)))
                        .await?;
                    tracing::info!(?out, "Gmail draft copy is gone");
                    if out.0 == gmail_drafts::Outcome::Dropped {
                        let _ = self.state.ui_tx.send(UiEvent::DraftChanged {
                            key: out.1,
                            kind: "dropped".into(),
                        });
                    }
                }
                Ok(_) => {}
                Err(e) if is_connection_error(&e) => return Err(e),
                Err(e) => tracing::warn!(error = %e, "draft copy check refused"),
            }
        }
        Ok(())
    }

    /// Label the All Mail copies with this Message-ID `\Trash` (Gmail moves them to the Trash).
    /// None found = already gone.
    async fn trash_copy(&mut self, s: &mut ImapSession, message_id: &str) -> anyhow::Result<()> {
        let Some(q) = draft_copy_query(message_id) else {
            return Ok(());
        };
        let uids = client::uid_search(s, &q).await?;
        client::store_labels(s, &uids, &["\\Trash".to_string()], &[]).await
    }

    /// Run due queue rows: merged batches first; a batch answered NO / BAD is split and each
    /// row retried alone, so one bad row does not hold back the rest.
    async fn run_queue(&mut self, s: &mut ImapSession) -> anyhow::Result<()> {
        loop {
            let rows = self
                .state
                .db
                .call(|c| {
                    let mut rows = imap_queue::due(c, now_unix(), QUEUE_BATCH)?;
                    // Whole-thread rows get the thread's UIDs now, so they can merge.
                    for r in &mut rows {
                        if let (Some(t), imap_queue::Op::Labels { uids, .. }) =
                            (r.gm_thrid, &mut r.op)
                            && uids.is_empty()
                        {
                            *uids = threads::thread_uids(c, t)?;
                        }
                    }
                    Ok(rows)
                })
                .await?;
            if rows.is_empty() {
                return Ok(());
            }
            let by_id: HashMap<i64, imap_queue::Row> =
                rows.iter().map(|r| (r.id, r.clone())).collect();
            // Threads / UIDs with a refused row in this pass: their later rows wait (the
            // next `due` holds them back while the refused row backs off).
            let mut blocked_threads: Vec<i64> = Vec::new();
            let mut blocked_uids: Vec<u32> = Vec::new();
            for b in imap_queue::merge_queue(&rows) {
                let held = b.ids.iter().any(|id| {
                    let r = &by_id[id];
                    r.gm_thrid.is_some_and(|t| blocked_threads.contains(&t))
                        || r.op.uids().iter().any(|u| blocked_uids.contains(u))
                });
                if held {
                    continue;
                }
                // A refused batch is halved until the refused rows are alone.
                let mut work: VecDeque<Vec<i64>> = VecDeque::from([b.ids.clone()]);
                while let Some(ids) = work.pop_front() {
                    let part: Vec<imap_queue::Row> =
                        ids.iter().map(|id| by_id[id].clone()).collect();
                    // A row refused earlier in this split blocks later rows of its thread / UIDs.
                    if part.iter().any(|r| {
                        r.gm_thrid.is_some_and(|t| blocked_threads.contains(&t))
                            || r.op.uids().iter().any(|u| blocked_uids.contains(u))
                    }) {
                        continue;
                    }
                    let merged = imap_queue::merge_queue(&part);
                    let op = match merged.as_slice() {
                        [one] => imap_queue::to_gmail_op(one.gm_thrid, one.op.clone()),
                        _ => imap_queue::to_gmail_op(b.gm_thrid, b.op.clone()),
                    };
                    let Some(err) = self.run_queued(s, op, &ids).await? else {
                        continue;
                    };
                    if ids.len() > 1 {
                        let (l, r) = ids.split_at(ids.len() / 2);
                        work.push_front(r.to_vec());
                        work.push_front(l.to_vec());
                        continue;
                    }
                    for r in &part {
                        blocked_threads.extend(r.gm_thrid);
                        blocked_uids.extend_from_slice(r.op.uids());
                    }
                    self.queue_failed(ids, err).await?;
                }
            }
            if !blocked_threads.is_empty() || !blocked_uids.is_empty() {
                // Held rows run on the next pass, after their refused row is due again.
                return Ok(());
            }
        }
    }

    /// Run pending project label jobs (CREATE / RENAME / merge / DELETE) in id order. A
    /// refused job keeps its row and ends the pass (the next pass retries); connection errors
    /// propagate. The row is re-read right before it runs.
    async fn run_label_jobs(&mut self, s: &mut ImapSession) -> anyhow::Result<()> {
        let rows = self
            .state
            .db
            .call(|c| imap_jobs::list_label_rows(c, JOBS_BATCH))
            .await?;
        for row in rows {
            let check = row.clone();
            if !self
                .state
                .db
                .call(move |c| imap_jobs::still_current(c, &check))
                .await?
            {
                continue;
            }
            match bounded(self.timing, Bound::Command, self.run_label_job(s, &row)).await {
                Ok(()) => {}
                Err(e) if is_connection_error(&e) => return Err(e),
                Err(e) => {
                    tracing::warn!(key = %row.key, error = %format!("{e:#}"), "label job refused; retrying next pass");
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    async fn run_label_job(
        &mut self,
        s: &mut ImapSession,
        row: &imap_jobs::Stored,
    ) -> anyhow::Result<()> {
        match &row.job {
            imap_jobs::Job::CreateLabel { label } => {
                match client::create_label(s, label).await {
                    Ok(()) => tracing::info!(%label, "created Gmail label"),
                    Err(e) if !is_connection_error(&e) => {
                        tracing::debug!(%label, error = %format!("{e:#}"), "CREATE refused (exists)")
                    }
                    Err(e) => return Err(e),
                }
                let l = label.clone();
                self.state
                    .db
                    .call(move |c| wf::add_gmail_label(c, &l))
                    .await?;
                self.label_job_done(&row.key).await
            }
            imap_jobs::Job::RenameLabel { from, to } => {
                match client::rename_label(s, from, to).await {
                    Ok(()) => {}
                    Err(e) if is_connection_error(&e) => return Err(e),
                    Err(e) => {
                        let text = format!("{e:#}");
                        if client::is_exists_refusal(&text) {
                            // Target exists in Gmail: merge instead.
                            let merge = imap_jobs::Job::MergeLabel {
                                from: from.clone(),
                                to: to.clone(),
                            };
                            let key = row.key.clone();
                            self.state
                                .db
                                .call(move |c| {
                                    imap_jobs::put(c, &merge, None, now_unix())?;
                                    imap_jobs::remove(c, &key)
                                })
                                .await?;
                            return self.merge_label(s, from, to).await;
                        }
                        if !text.to_ascii_uppercase().contains("NONEXISTENT") {
                            return Err(e);
                        }
                        // Gmail has no such label (no mail ever carried it): nothing to move.
                    }
                }
                self.label_job_done(&row.key).await
            }
            imap_jobs::Job::MergeLabel { from, to } => self.merge_label(s, from, to).await,
            imap_jobs::Job::DeleteLabel { label } => {
                match client::delete_label(s, label).await {
                    Ok(()) => {}
                    Err(e) if is_connection_error(&e) => return Err(e),
                    Err(e) => {
                        tracing::debug!(%label, error = %format!("{e:#}"), "DELETE refused (gone already)")
                    }
                }
                self.label_job_done(&row.key).await
            }
            _ => Ok(()),
        }
    }

    /// STORE `to` on every message carrying `from`, then `DELETE from`; drops the merge row.
    async fn merge_label(
        &mut self,
        s: &mut ImapSession,
        from: &str,
        to: &str,
    ) -> anyhow::Result<()> {
        let q = format!(
            "X-GM-LABELS {}",
            client::quote(&super::labels::encode(from))
        );
        let uids = client::uid_search_checked(s, &q).await?;
        client::store_labels(s, &uids, &[to.to_string()], &[]).await?;
        match client::delete_label(s, from).await {
            Ok(()) => {}
            Err(e) if is_connection_error(&e) => return Err(e),
            Err(e) => {
                tracing::debug!(label = %from, error = %format!("{e:#}"), "DELETE refused (gone already)")
            }
        }
        let key = imap_jobs::Job::MergeLabel {
            from: from.to_string(),
            to: to.to_string(),
        }
        .key();
        self.label_job_done(&key).await
    }

    async fn label_job_done(&self, key: &str) -> anyhow::Result<()> {
        let key = key.to_string();
        self.state
            .db
            .call(move |c| imap_jobs::remove(c, &key))
            .await?;
        Ok(())
    }

    /// Run `imap_jobs` rows left by a full channel, offline time or a restart (fix WP-4). Rows
    /// whose request is also waiting on the channel run from there. Gmail's answer deletes the
    /// row (in [`Self::execute`]); a connection error keeps it.
    async fn run_jobs(&mut self, s: &mut ImapSession) -> anyhow::Result<()> {
        let rows = self
            .state
            .db
            .call(|c| imap_jobs::list(c, JOBS_BATCH))
            .await?;
        let waiting: Vec<String> = self.pending.iter().filter_map(job_key).collect();
        for row in rows {
            if waiting.contains(&row.key) {
                continue;
            }
            // Listed a while ago: a row released or replaced since (undo after a timeout)
            // must not run now.
            let check = row.clone();
            if !self
                .state
                .db
                .call(move |c| imap_jobs::still_current(c, &check))
                .await?
            {
                continue;
            }
            // Nobody waits for this answer; the receiver lives until the command ran so the
            // command does not count as abandoned.
            let Some((cmd, _rx)) = job_command(row) else {
                continue;
            };
            if let Err((e, _)) = self.execute(s, cmd).await {
                return Err(e);
            }
        }
        Ok(())
    }

    /// Gmail answered a request with a write-ahead row: drop the row.
    async fn job_answered(&self, key: Option<String>) {
        let Some(key) = key else { return };
        if let Err(e) = self
            .state
            .db
            .call(move |c| imap_jobs::remove(c, &key))
            .await
        {
            tracing::warn!(error = %e, "imap_jobs row not removed (runs again; idempotent)");
        }
    }

    /// Run one queued op; on OK delete its rows. `Some(error)` for a NO / BAD,
    /// `Err` for a connection failure.
    async fn run_queued(
        &mut self,
        s: &mut ImapSession,
        op: GmailOp,
        ids: &[i64],
    ) -> anyhow::Result<Option<String>> {
        match bounded(self.timing, Bound::Command, self.run_op(s, op)).await {
            Ok(()) => {
                let ids = ids.to_vec();
                self.state
                    .db
                    .call(move |c| imap_queue::done(c, &ids))
                    .await?;
                Ok(None)
            }
            Err(e) if is_connection_error(&e) => Err(e),
            Err(e) => Ok(Some(format!("{e:#}"))),
        }
    }

    async fn queue_failed(&mut self, ids: Vec<i64>, err: String) -> anyhow::Result<()> {
        tracing::warn!(?ids, error = %err, "queued STORE refused; backing off");
        self.state
            .db
            .call(move |c| imap_queue::failed(c, &ids, &err, now_unix()))
            .await?;
        Ok(())
    }

    fn items(&self, base: &str) -> String {
        if self.condstore {
            base.replacen(')', " MODSEQ)", 1)
        } else {
            base.to_string()
        }
    }

    async fn load_state(&self) -> anyhow::Result<Option<SyncState>> {
        let name = self.boxes.all.clone();
        Ok(self
            .state
            .db
            .call(move |c| threads::get_sync_state(c, &name))
            .await?)
    }

    async fn save_state(&self, st: SyncState) -> anyhow::Result<()> {
        let name = self.boxes.all.clone();
        self.state
            .db
            .call(move |c| threads::set_sync_state(c, &name, st))
            .await?;
        Ok(())
    }

    /// Backfill (first run / UIDVALIDITY change) or delta + flag refresh.
    async fn initial(
        &mut self,
        s: &mut ImapSession,
        mailbox_modseq: Option<u64>,
    ) -> anyhow::Result<()> {
        match self.load_state().await? {
            Some(st) if st.uid_validity == self.uid_validity => {
                self.refresh(s, mailbox_modseq).await
            }
            prev => {
                if prev.is_some() {
                    tracing::warn!(
                        uid_validity = self.uid_validity,
                        "UIDVALIDITY changed; re-backfilling"
                    );
                }
                let months = self.state.cfg.gmail.sync_months_back;
                let since = client::since_date(now_unix(), months);
                let query = format!("SINCE {since}");
                let uids =
                    bounded(self.timing, Bound::Command, client::uid_search(s, &query)).await?;
                tracing::info!(count = uids.len(), %since, "IMAP backfill");
                let mut st = SyncState {
                    uid_validity: self.uid_validity,
                    last_uid: 0,
                    highest_modseq: mailbox_modseq.unwrap_or(0),
                };
                self.save_state(st).await?;
                self.set_backfill(false, 0).await?;
                self.ingest_uids(s, &uids, true, &mut st, Some(0)).await
            }
        }
    }

    /// Delta: new UIDs above `last_uid`, plus `CHANGEDSINCE` flag/label changes.
    async fn refresh(
        &mut self,
        s: &mut ImapSession,
        mailbox_modseq: Option<u64>,
    ) -> anyhow::Result<()> {
        let Some(mut st) = self.load_state().await? else {
            return Ok(());
        };
        if self.condstore && st.highest_modseq > 0 && st.last_uid > 0 {
            let since = imap_queue::now_ms();
            let set = format!("1:{}", st.last_uid);
            let items = format!(
                "{} (CHANGEDSINCE {})",
                self.items(FETCH_FLAGS),
                st.highest_modseq
            );
            let changed = bounded(
                self.timing,
                Bound::Fetch,
                client::uid_fetch(s, &set, &items),
            )
            .await?;
            if !changed.is_empty() {
                tracing::debug!(count = changed.len(), "IMAP flag changes");
            }
            for f in &changed {
                st.highest_modseq = st.highest_modseq.max(f.modseq.unwrap_or(0));
            }
            // A move made while the fetch was in flight is still queued: its labels would
            // revert it, so those threads keep their container (flags still update).
            let cmds = drain(self.rx);
            absorb(self.state, cmds, self.pending).await?;
            let thrids = self
                .state
                .db
                .call(move |c| {
                    let skip = imap_queue::queued_label_threads(c)?;
                    apply_flag_changes_since(c, &changed, &skip, since)
                })
                .await?;
            for gm_thrid in thrids {
                let _ = self.state.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid });
            }
        }
        if let Some(m) = mailbox_modseq {
            st.highest_modseq = st.highest_modseq.max(m);
        }
        let query = format!("UID {}:*", st.last_uid.saturating_add(1));
        let uids: Vec<u32> = bounded(self.timing, Bound::Command, client::uid_search(s, &query))
            .await?
            .into_iter()
            .filter(|u| *u > st.last_uid)
            .collect();
        self.save_state(st).await?;
        // A backfill cut short by a reconnect finishes here: keep counting.
        let track = self
            .state
            .db
            .call(|c| read_backfill(c))
            .await?
            .filter(|b| !b.done)
            .map(|b| b.stored);
        self.ingest_uids(s, &uids, false, &mut st, track).await
    }

    async fn set_backfill(&self, done: bool, stored: i64) -> anyhow::Result<()> {
        self.state
            .db
            .call(move |c| write_backfill(c, Backfill { done, stored }))
            .await?;
        Ok(())
    }

    /// Fetch and ingest `uids` in chunks, advancing and saving the cursor per chunk.
    async fn ingest_uids(
        &mut self,
        s: &mut ImapSession,
        uids: &[u32],
        backfill: bool,
        st: &mut SyncState,
        mut track: Option<i64>,
    ) -> anyhow::Result<()> {
        let items = self.items(FETCH_FULL);
        for chunk in uids.chunks(FETCH_CHUNK) {
            // One bound per round trip (size query, each <= 32 MB batch), not per chunk: a
            // slow but progressing chunk must not time out and refetch forever.
            let fetched = client::uid_fetch_capped_each(
                s,
                chunk,
                &items,
                Some(self.timing.limit(Bound::Fetch)),
            )
            .await?;
            let n = fetched.len() as i64;
            // Smart rules: read once per chunk (live mail only).
            let rules = if backfill {
                None
            } else {
                Some(Arc::new(
                    self.state.db.call(|c| smart_rules::load_enabled(c)).await?,
                ))
            };
            for f in fetched {
                st.last_uid = st.last_uid.max(f.uid);
                st.highest_modseq = st.highest_modseq.max(f.modseq.unwrap_or(0));
                self.ingest_one(f, backfill, rules.clone()).await?;
            }
            if let Some(max) = chunk.iter().max() {
                st.last_uid = st.last_uid.max(*max);
            }
            self.save_state(*st).await?;
            if let Some(stored) = &mut track {
                *stored += n;
                self.set_backfill(false, *stored).await?;
            } else if n > 0 {
                tracing::info!(count = n, "new mail ingested");
            }
            // Service APPENDs / label moves between chunks (long backfills); the chunk's
            // label STOREs are queued rows by now and merge into a few STOREs.
            self.run_commands(s).await?;
        }
        if let Some(stored) = track {
            tracing::info!(stored, "IMAP backfill done");
            self.set_backfill(true, stored).await?;
        }
        Ok(())
    }

    /// Parse (outside the database lock), then ingest and queue its Gmail label changes in
    /// one transaction. The STOREs run with the next `run_commands`.
    async fn ingest_one(
        &mut self,
        f: FetchedMessage,
        backfill: bool,
        rules: Option<Arc<Vec<CompiledRule>>>,
    ) -> anyhow::Result<()> {
        // Gmail drafts are not mail: ours are skipped, ones written in Gmail become server
        // drafts (live mail only; a backfill would import every old draft).
        if is_draft(&f) {
            if !backfill {
                self.import_draft(f).await;
            }
            return Ok(());
        }
        let cfg = std::sync::Arc::clone(&self.state.cfg);
        let (f, parsed) = tokio::task::spawn_blocking(move || {
            let p = parse_fetched(&f);
            (f, p)
        })
        .await?;
        let out = self
            .state
            .db
            .call(move |c| {
                ingest_queued(
                    c,
                    &cfg,
                    &f,
                    parsed,
                    backfill,
                    rules.as_deref().map(Vec::as_slice),
                    now_unix(),
                )
            })
            .await?;
        if out.inserted && !backfill {
            let _ = self.state.ui_tx.send(UiEvent::NewMail {
                gm_thrid: out.gm_thrid,
            });
        } else if out.container_changed {
            let _ = self.state.ui_tx.send(UiEvent::ThreadUpdated {
                gm_thrid: out.gm_thrid,
            });
        }
        Ok(())
    }

    /// Once per account (`app_kv` `drafts_scan_v1`), after the first sync: import the newest
    /// drafts that were already in Gmail (backfill skips drafts; live sync only sees new ones).
    async fn scan_drafts(&mut self, s: &mut ImapSession) -> anyhow::Result<()> {
        let done = self
            .state
            .db
            .call(|c| {
                Ok(c.query_row(
                    "SELECT EXISTS(SELECT 1 FROM app_kv WHERE key = ?1)",
                    [DRAFTS_SCAN_KEY],
                    |r| r.get::<_, bool>(0),
                )?)
            })
            .await?;
        if done {
            return Ok(());
        }
        let mut uids = bounded(
            self.timing,
            Bound::Command,
            client::uid_search_checked(s, "DRAFT"),
        )
        .await?;
        uids.sort_unstable();
        let from = uids.len().saturating_sub(DRAFTS_SCAN_MAX);
        let items = self.items(FETCH_FULL);
        let mut n = 0;
        let mut failed = 0;
        for chunk in uids[from..].chunks(FETCH_CHUNK) {
            let fetched = client::uid_fetch_capped_each(
                s,
                chunk,
                &items,
                Some(self.timing.limit(Bound::Fetch)),
            )
            .await?;
            for f in fetched.into_iter().filter(is_draft) {
                if !self.import_draft(f).await {
                    failed += 1;
                }
                n += 1;
            }
        }
        tracing::info!(found = n, failed, "Gmail drafts scanned");
        if failed > 0 {
            // Marker stays unset: the next connection scans again (see `scan_failed`).
            self.scan_failed().await?;
            return Ok(());
        }
        self.state
            .db
            .call(|c| {
                c.execute(
                    "INSERT OR REPLACE INTO app_kv (key, value) VALUES (?1, '1')",
                    [DRAFTS_SCAN_KEY],
                )?;
                Ok(())
            })
            .await?;
        Ok(())
    }

    /// A scan that did not finish: counted in `app_kv`; after `DRAFTS_SCAN_TRIES` tries the
    /// marker is set anyway so a lasting refusal does not repeat on every connection.
    async fn scan_failed(&mut self) -> anyhow::Result<()> {
        self.state
            .db
            .call(|c| {
                let seen: i64 = c.query_row(
                    "SELECT COALESCE((SELECT CAST(value AS INTEGER) FROM app_kv WHERE key = 'drafts_scan_tries'), 0)",
                    [],
                    |r| r.get(0),
                )?;
                let tries = seen + 1;
                c.execute(
                    "INSERT OR REPLACE INTO app_kv (key, value) VALUES ('drafts_scan_tries', ?1)",
                    [tries.to_string()],
                )?;
                if tries >= DRAFTS_SCAN_TRIES {
                    c.execute(
                        "INSERT OR REPLACE INTO app_kv (key, value) VALUES (?1, '1')",
                        [DRAFTS_SCAN_KEY],
                    )?;
                }
                Ok(())
            })
            .await?;
        Ok(())
    }

    /// Import a Gmail-written draft (`draft_import`); a failure is logged, never fatal.
    /// Returns false when it failed (a draft skipped on purpose counts as done).
    async fn import_draft(&mut self, f: FetchedMessage) -> bool {
        let cfg = Arc::clone(&self.state.cfg);
        let r = self
            .state
            .db
            .call(move |c| Ok(super::draft_import::import(c, &cfg, &f, now_unix() * 1000)))
            .await;
        match r {
            Ok(Ok(Some(key))) => {
                tracing::info!(%key, "Gmail draft imported");
                let _ = self.state.ui_tx.send(UiEvent::DraftChanged {
                    key,
                    kind: "imported".into(),
                });
                true
            }
            Ok(Ok(None)) => true,
            Ok(Err(e)) | Err(e) => {
                tracing::warn!(error = %e, "Gmail draft import failed");
                false
            }
        }
    }

    /// Execute one command. A tagged NO/BAD fails only this command (reported to
    /// its ack, or logged); on a connection-level error, returns `Err` with the
    /// command for replay when it is safe to retry (label/flag updates).
    async fn execute(&mut self, s: &mut ImapSession, cmd: ImapCommand) -> Result<(), CmdError> {
        let fatal = |e: anyhow::Error, retry: Option<ImapCommand>| -> Result<(), CmdError> {
            if is_connection_error(&e) {
                Err((e, retry))
            } else {
                Ok(())
            }
        };
        if is_abandoned(&cmd) {
            if let ImapCommand::AppendSent { outbox_id, .. } = &cmd {
                tracing::info!(%outbox_id, "APPEND abandoned by caller; skipped");
            }
            return Ok(());
        }
        match cmd {
            ImapCommand::SetLabels {
                gm_thrid,
                uids,
                add,
                remove,
            } => {
                let op = GmailOp::Labels {
                    gm_thrid,
                    uids,
                    add,
                    remove,
                };
                match bounded(self.timing, Bound::Command, self.run_op(s, op.clone())).await {
                    Ok(()) => {
                        imap_queue::memory_only_done(1);
                        Ok(())
                    }
                    Err(e) => {
                        tracing::warn!(?gm_thrid, error = %format!("{e:#}"), "label STORE failed");
                        if !is_connection_error(&e) {
                            // Refused (NO / BAD): dropped, so no longer pending.
                            imap_queue::memory_only_done(1);
                        }
                        fatal(e, Some(op.into()))
                    }
                }
            }
            ImapCommand::ListLabels { ack } => {
                let res = bounded(self.timing, Bound::Command, self.list_labels(s)).await;
                let _ = ack.send(res.as_ref().map(Vec::clone).map_err(ack_text));
                match res {
                    Ok(_) => Ok(()),
                    Err(e) => fatal(e, None),
                }
            }
            ImapCommand::FetchSpam { limit, ack } => {
                let res = bounded(self.timing, Bound::Fetch, async {
                    self.select_junk(s, true).await?;
                    self.fetch_spam(s, limit).await
                })
                .await;
                let _ = ack.send(res.as_ref().map(|n| *n).map_err(ack_text));
                self.after_junk(s, res.err()).await
            }
            ImapCommand::Spam {
                gm_msgid,
                action,
                ack,
            } => {
                let res = bounded(self.timing, Bound::Command, async {
                    self.select_junk(s, false).await?;
                    self.spam_action(s, gm_msgid, action).await
                })
                .await;
                let _ = ack.send(res.as_ref().map(|_| ()).map_err(ack_text));
                self.after_junk(s, res.err()).await
            }
            ImapCommand::MoveOut {
                gm_thrid,
                uids,
                dest,
                ack,
            } => {
                let res = bounded(
                    self.timing,
                    Bound::Command,
                    self.move_out(s, gm_thrid, &uids, dest),
                )
                .await;
                match &res {
                    Ok(n) => {
                        tracing::info!(gm_thrid, moved = n, ?dest, "moved thread out of All Mail")
                    }
                    Err(e) => {
                        tracing::warn!(gm_thrid, ?dest, error = %format!("{e:#}"), "UID MOVE failed")
                    }
                }
                let _ = ack.send(res.as_ref().map(|_| ()).map_err(ack_text));
                if res
                    .as_ref()
                    .map_or_else(|e| !is_connection_error(e), |_| true)
                {
                    self.job_answered(Some(format!("move:{gm_thrid}"))).await;
                }
                match res {
                    Ok(_) => Ok(()),
                    Err(e) => fatal(e, None),
                }
            }
            ImapCommand::FetchRaw { gm_msgid, ack } => {
                let res = bounded(self.timing, Bound::Fetch, self.fetch_raw(s, gm_msgid)).await;
                match res {
                    Ok(r) => {
                        let _ = ack.send(r);
                        Ok(())
                    }
                    Err(e) => {
                        let _ = ack.send(Err(ack_text(&e)));
                        fatal(e, None)
                    }
                }
            }
            ImapCommand::SetFlags { uids, add, remove } => {
                let store = client::store_flags(s, &uids, &add, &remove);
                match bounded(self.timing, Bound::Command, store).await {
                    Ok(()) => {
                        imap_queue::memory_only_done(1);
                        Ok(())
                    }
                    Err(e) => {
                        tracing::warn!(error = %format!("{e:#}"), "flag STORE failed");
                        if !is_connection_error(&e) {
                            imap_queue::memory_only_done(1);
                        }
                        fatal(e, Some(ImapCommand::SetFlags { uids, add, remove }))
                    }
                }
            }
            ImapCommand::AppendSent {
                raw,
                outbox_id,
                message_id,
                ack,
            } => {
                let res = bounded(
                    self.timing,
                    Bound::Fetch,
                    self.append_once(s, &raw, &message_id),
                )
                .await;
                match &res {
                    Ok(true) => tracing::info!(%outbox_id, "APPENDed sent copy"),
                    Ok(false) => {
                        tracing::info!(%outbox_id, "sent copy already archived; APPEND skipped")
                    }
                    Err(e) => {
                        tracing::warn!(%outbox_id, error = %format!("{e:#}"), "APPEND failed")
                    }
                }
                if let Some(ack) = ack {
                    let _ = ack.send(res.as_ref().map(|_| ()).map_err(ack_text));
                }
                if res
                    .as_ref()
                    .map_or_else(|e| !is_connection_error(e), |_| true)
                {
                    self.job_answered(Some(format!("append:{outbox_id}"))).await;
                }
                match res {
                    Ok(_) => Ok(()),
                    Err(e) => fatal(e, None),
                }
            }
            ImapCommand::AppendDraft {
                raw,
                key,
                rev,
                message_id,
            } => {
                let res = bounded(
                    self.timing,
                    Bound::Fetch,
                    self.append_draft_once(s, &raw, &message_id),
                )
                .await;
                let job_key = format!("draft:{key}");
                match res {
                    Ok(appended) => {
                        if !appended {
                            tracing::info!(%key, "draft copy already in Gmail; APPEND skipped");
                        }
                        let (k, mid) = (key, message_id);
                        if let Err(e) = self
                            .state
                            .db
                            .call(move |c| gmail_drafts::appended(c, &k, rev, &mid))
                            .await
                        {
                            // Row kept: it runs again and finds the copy (no duplicate).
                            tracing::warn!(error = %e, "draft mirror state not saved");
                            return Ok(());
                        }
                        self.job_answered(Some(job_key)).await;
                        Ok(())
                    }
                    Err(e) if is_connection_error(&e) => Err((e, None)),
                    Err(e) => {
                        tracing::warn!(%key, error = %format!("{e:#}"), "draft APPEND refused");
                        let err = format!("{e:#}");
                        let k = key;
                        if let Err(e) = self
                            .state
                            .db
                            .call(move |c| gmail_drafts::failed_append(c, &k, now_unix(), &err))
                            .await
                        {
                            tracing::warn!(error = %e, "draft failure not saved");
                            return Ok(());
                        }
                        self.job_answered(Some(job_key)).await;
                        Ok(())
                    }
                }
            }
            ImapCommand::Wake => Ok(()),
            ImapCommand::SearchRaw { query, ack } => {
                let res = bounded(self.timing, Bound::Fetch, self.search(s, &query)).await;
                let reply = res.as_ref().map(Vec::clone).map_err(ack_text);
                let _ = ack.send(reply);
                match res {
                    Ok(_) => Ok(()),
                    Err(e) => fatal(e, None),
                }
            }
        }
    }

    /// Run one Gmail op. Added user labels unknown to `gmail_labels` are created first.
    async fn run_op(&mut self, s: &mut ImapSession, op: GmailOp) -> anyhow::Result<()> {
        match op {
            GmailOp::Labels {
                gm_thrid,
                uids,
                add,
                remove,
            } => {
                let uids = match (uids.is_empty(), gm_thrid) {
                    (true, Some(t)) => {
                        self.state
                            .db
                            .call(move |c| threads::thread_uids(c, t))
                            .await?
                    }
                    _ => uids,
                };
                self.ensure_labels(s, &add).await?;
                client::store_labels(s, &uids, &add, &remove).await
            }
            GmailOp::Flags { uids, add, remove } => {
                client::store_flags(s, &uids, &add, &remove).await
            }
        }
    }

    /// `CREATE` user labels not yet known locally (a NO means it already exists).
    async fn ensure_labels(
        &mut self,
        s: &mut ImapSession,
        labels: &[String],
    ) -> anyhow::Result<()> {
        for label in labels.iter().filter(|l| super::labels::is_user_label(l)) {
            let l = label.clone();
            if self
                .state
                .db
                .call(move |c| wf::gmail_label_exists(c, &l))
                .await?
            {
                continue;
            }
            match client::create_label(s, label).await {
                Ok(()) => tracing::info!(%label, "created Gmail label"),
                Err(e) if !is_connection_error(&e) => {
                    tracing::debug!(%label, error = %format!("{e:#}"), "CREATE refused (exists?)")
                }
                Err(e) => return Err(e),
            }
            let l = label.clone();
            self.state
                .db
                .call(move |c| wf::add_gmail_label(c, &l))
                .await?;
        }
        Ok(())
    }

    /// LIST → store user labels.
    async fn list_labels(&mut self, s: &mut ImapSession) -> anyhow::Result<Vec<String>> {
        let list = client::list_mailboxes(s).await?;
        let labels = super::labels::user_labels(&list);
        let stored = labels.clone();
        self.state
            .db
            .call(move |c| wf::replace_gmail_labels(c, &stored))
            .await?;
        Ok(labels)
    }

    /// SELECT (or EXAMINE, read-only) the spam mailbox, remembering its UIDVALIDITY.
    async fn select_junk(&mut self, s: &mut ImapSession, examine: bool) -> anyhow::Result<()> {
        let junk = self.boxes.junk.clone();
        let mb = if examine {
            s.examine(&junk).await
        } else {
            s.select(&junk).await
        }
        .map_err(|e| anyhow::Error::from(e).context(format!("SELECT {junk}")))?;
        self.junk_validity = mb.uid_validity.unwrap_or(0);
        Ok(())
    }

    /// Re-select All Mail after visiting another mailbox. A failure is reported as
    /// a connection error (forces a reconnect, so IDLE never runs on the wrong mailbox).
    async fn reselect_all(&mut self, s: &mut ImapSession) -> anyhow::Result<()> {
        let all = self.boxes.all.clone();
        let back = if self.condstore {
            s.select_condstore(&all).await.map(|_| ())
        } else {
            s.select(&all).await.map(|_| ())
        };
        back.map_err(|e| {
            anyhow::Error::new(std::io::Error::other(format!(
                "re-SELECT {all} failed: {e}"
            )))
        })
    }

    /// Back to All Mail after a spam command (the ack already has the command's own
    /// result). A failed re-select forces a reconnect; otherwise schedule a refresh
    /// (a not-spam message lands in All Mail without an IDLE event).
    async fn after_junk(
        &mut self,
        s: &mut ImapSession,
        cmd_err: Option<anyhow::Error>,
    ) -> Result<(), CmdError> {
        // A dead session is not re-selected (that would wait out another bound).
        if let Some(e) = cmd_err
            && is_connection_error(&e)
        {
            return Err((e, None));
        }
        if let Err(e) = bounded(self.timing, Bound::Command, self.reselect_all(s)).await {
            return Err((e, None));
        }
        self.refresh_pending = true;
        Ok(())
    }

    /// Newest `limit` messages of the selected spam mailbox → `spam_messages`.
    async fn fetch_spam(&mut self, s: &mut ImapSession, limit: usize) -> anyhow::Result<usize> {
        let uids = client::uid_search(s, "ALL").await?;
        let newest = &uids[uids.len().saturating_sub(limit)..];
        let mut rows = Vec::with_capacity(newest.len());
        for chunk in newest.chunks(FETCH_CHUNK) {
            for f in client::uid_fetch_capped(s, chunk, FETCH_FULL).await? {
                rows.push(spam_row(&f, self.junk_validity));
            }
        }
        let n = rows.len();
        self.state
            .db
            .call(move |c| wf::replace_spam(c, &rows))
            .await?;
        Ok(n)
    }

    /// Move one stored spam message to INBOX (not spam) or Trash (delete).
    async fn spam_action(
        &mut self,
        s: &mut ImapSession,
        gm_msgid: i64,
        action: SpamAction,
    ) -> anyhow::Result<()> {
        let row = self
            .state
            .db
            .call(move |c| wf::get_spam(c, gm_msgid))
            .await?
            .ok_or_else(|| client::Rejected("spam message not found".into()))?;
        if row.uid_validity != self.junk_validity {
            return Err(
                client::Rejected("spam mailbox changed; refresh the spam view".into()).into(),
            );
        }
        let target = match action {
            SpamAction::NotSpam => "INBOX".to_string(),
            SpamAction::Delete => self.boxes.trash.clone(),
        };
        // MOVE of a vanished UID answers OK and does nothing: check it is still there.
        if !client::uid_search(s, &format!("UID {}", row.uid))
            .await?
            .contains(&row.uid)
        {
            self.state
                .db
                .call(move |c| wf::delete_spam(c, gm_msgid))
                .await?;
            return Err(client::Rejected("message is no longer in spam".into()).into());
        }
        s.uid_mv(row.uid.to_string(), &target).await?;
        self.state
            .db
            .call(move |c| wf::delete_spam(c, gm_msgid))
            .await?;
        Ok(())
    }

    /// `UID MOVE` the given All Mail UIDs of thread `gm_thrid` to `dest`. MOVE of a vanished
    /// UID answers OK and does nothing, and a UID could hold another message after a
    /// resync, so only UIDs still present with this X-GM-THRID are moved; returns how many.
    async fn move_out(
        &mut self,
        s: &mut ImapSession,
        gm_thrid: i64,
        uids: &[u32],
        dest: MoveDest,
    ) -> anyhow::Result<usize> {
        let target = dest.mailbox(&self.boxes).to_string();
        let mut moved = 0;
        for set in client::uid_sets(uids) {
            let meta = client::uid_fetch(s, &set, "(UID X-GM-MSGID X-GM-THRID)").await?;
            let present = thread_uids_present(&meta, uids, gm_thrid);
            if present.len() < meta.iter().filter(|m| uids.contains(&m.uid)).count() {
                tracing::warn!(
                    gm_thrid,
                    "UIDs now hold messages of another thread; skipped"
                );
            }
            if present.is_empty() {
                continue;
            }
            s.uid_mv(client::uid_set(&present), &target)
                .await
                .map_err(|e| anyhow::Error::from(e).context(format!("UID MOVE to {target}")))?;
            moved += present.len();
        }
        Ok(moved)
    }

    /// Raw bytes of one stored message. The outer `Err` is a connection / protocol failure;
    /// the inner one is the reason to hand to the caller (not found, too large).
    async fn fetch_raw(
        &mut self,
        s: &mut ImapSession,
        gm_msgid: i64,
    ) -> anyhow::Result<Result<Vec<u8>, String>> {
        let uid = self
            .state
            .db
            .call(move |c| {
                use rusqlite::OptionalExtension;
                Ok(c.query_row(
                    "SELECT imap_uid FROM messages WHERE gm_msgid = ?1",
                    [gm_msgid],
                    |r| r.get::<_, u32>(0),
                )
                .optional()?)
            })
            .await?;
        let Some(uid) = uid else {
            return Ok(Err(super::FETCH_NOT_FOUND.into()));
        };
        let got = client::uid_fetch_capped(s, &[uid], FETCH_FULL).await?;
        let Some(m) = got
            .into_iter()
            .find(|m| m.uid == uid && m.gm_msgid == gm_msgid as u64)
        else {
            return Ok(Err(super::FETCH_NOT_FOUND.into()));
        };
        let raw = m.raw.unwrap_or_default();
        if client::is_stub(&raw) {
            return Ok(Err(super::FETCH_TOO_LARGE.into()));
        }
        Ok(Ok(raw))
    }

    /// APPEND unless a sent copy with `message_id` already exists (a previous
    /// APPEND whose ack was lost). `Ok(true)` = appended, `Ok(false)` = skipped.
    async fn append_once(
        &mut self,
        s: &mut ImapSession,
        raw: &[u8],
        message_id: &str,
    ) -> anyhow::Result<bool> {
        if let Some(q) = sent_copy_query(message_id)
            && !client::uid_search(s, &q).await?.is_empty()
        {
            return Ok(false);
        }
        client::append_sent(s, &self.boxes.sent, raw).await?;
        Ok(true)
    }

    /// APPEND a draft copy unless one with `message_id` is already in Gmail (`true` = appended).
    async fn append_draft_once(
        &mut self,
        s: &mut ImapSession,
        raw: &[u8],
        message_id: &str,
    ) -> anyhow::Result<bool> {
        if let Some(q) = draft_copy_query(message_id)
            && !client::uid_search(s, &q).await?.is_empty()
        {
            return Ok(false);
        }
        client::append_draft(s, &self.boxes.drafts, raw).await?;
        Ok(true)
    }

    /// `X-GM-RAW` search; hydrates unknown messages (newest `SEARCH_LIMIT`).
    async fn search(&mut self, s: &mut ImapSession, query: &str) -> anyhow::Result<Vec<i64>> {
        let uids = client::search_raw(s, query).await?;
        let newest = &uids[uids.len().saturating_sub(SEARCH_LIMIT)..];
        if newest.is_empty() {
            return Ok(Vec::new());
        }
        let meta = client::uid_fetch(s, &client::uid_set(newest), FETCH_FLAGS).await?;
        let ids: Vec<i64> = meta.iter().map(|m| m.gm_msgid as i64).collect();
        let missing: Vec<u32> = self
            .state
            .db
            .call(move |c| {
                let mut out = Vec::new();
                for (i, id) in ids.iter().enumerate() {
                    if !threads::message_exists(c, *id)? {
                        out.push(i);
                    }
                }
                Ok(out)
            })
            .await?
            .into_iter()
            .map(|i| meta[i].uid)
            .collect();
        for chunk in missing.chunks(FETCH_CHUNK) {
            for f in client::uid_fetch_capped(s, chunk, FETCH_FULL).await? {
                self.ingest_one(f, true, None).await?;
            }
        }
        let mut thrids: Vec<i64> = Vec::new();
        for m in meta.iter().rev() {
            let t = m.gm_thrid as i64;
            if !thrids.contains(&t) {
                thrids.push(t);
            }
        }
        Ok(thrids)
    }
}

/// Spam snapshot row from a full FETCH in the spam mailbox.
pub fn spam_row(f: &FetchedMessage, uid_validity: u32) -> wf::SpamRow {
    let p = f.raw.as_deref().and_then(parse::parse).unwrap_or_default();
    wf::SpamRow {
        gm_msgid: f.gm_msgid as i64,
        gm_thrid: f.gm_thrid as i64,
        uid: f.uid,
        uid_validity,
        from_addr: p.from_addr,
        from_name: p.from_name,
        subject: p.subject,
        snippet: threads::make_snippet(&p.body_text, 160),
        received_at: f.internal_date.or(p.date).unwrap_or_else(now_unix),
    }
}

/// `UID STORE` needed to make Gmail labels match the local container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelChange {
    pub uids: Vec<u32>,
    pub add: Vec<String>,
    pub remove: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ingested {
    pub gm_thrid: i64,
    pub inserted: bool,
    pub container: Container,
    pub container_changed: bool,
    pub labels: Option<LabelChange>,
    /// Gmail ops from smart rules, run after `labels`.
    pub ops: Vec<GmailOp>,
}

/// Gmail labels a message in `container` should have added / removed, given its
/// current `labels`. `done` = no `c/*` label; done, feed and paper-trail are not in `\Inbox`
/// ([`Container::in_gmail_inbox`]).
pub fn label_delta(container: Container, labels: &[String]) -> (Vec<String>, Vec<String>) {
    let want = container.gmail_label();
    let has = |l: &str| labels.iter().any(|x| x == l);
    let add: Vec<String> = want.iter().filter(|l| !has(l)).cloned().collect();
    let mut remove: Vec<String> = labels
        .iter()
        .filter(|l| Container::from_gmail_label(l).is_some() && Some(*l) != want.as_ref())
        .cloned()
        .collect();
    if !container.in_gmail_inbox() && labels.iter().any(|l| is_inbox(l)) {
        remove.push(INBOX.to_string());
    }
    (add, remove)
}

/// Labels to add / remove when moving a whole thread from `prev` to `container`
/// (other messages' labels unknown, so every other `c/*` label is stripped).
/// A container outside the Gmail inbox (done, feed, paper-trail) removes `\Inbox`; moving
/// from one of those into the inbox adds it back.
pub fn thread_move_delta(
    prev: Option<Container>,
    container: Container,
) -> (Vec<String>, Vec<String>) {
    let want = container.gmail_label();
    let mut remove: Vec<String> = Container::ALL
        .iter()
        .filter_map(|c| c.gmail_label())
        .filter(|l| Some(l) != want.as_ref())
        .collect();
    let mut add: Vec<String> = want.into_iter().collect();
    if !container.in_gmail_inbox() {
        remove.push(INBOX.to_string());
    } else if prev.is_some_and(|p| !p.in_gmail_inbox()) {
        add.push(INBOX.to_string());
    }
    (add, remove)
}

/// Parse → triage → upsert one fetched message (spec §6 Task 1, §7.3).
///
/// `backfill`: historic mail. Gmail state wins (a `c/*` label, or archived → `done`);
/// only threads still in `\Inbox` without a container label go through triage, and
/// `\Inbox` is never removed in Gmail.
///
/// A new message still in `\Inbox` (no `c/*` label) re-triages a `done` thread
/// (an older archived message may have been ingested first, or a reply arrived);
/// only that message is relabeled, the rest of the thread is left untouched.
pub fn ingest(
    conn: &mut Connection,
    cfg: &Config,
    f: &FetchedMessage,
    backfill: bool,
) -> DbResult<Ingested> {
    let parsed = parse_fetched(f);
    in_savepoint(conn, |c| ingest_parsed(c, cfg, f, parsed, backfill, None))
}

/// A Gmail draft: `\Draft` flag or label (fix WP-2: the mirrored drafts live in All Mail too).
pub fn is_draft(f: &FetchedMessage) -> bool {
    f.flags
        .iter()
        .chain(&f.labels)
        .any(|x| x.eq_ignore_ascii_case("\\Draft"))
}

/// Parse a fetched message (CPU only; run before taking the database lock).
pub fn parse_fetched(f: &FetchedMessage) -> parse::ParsedMessage {
    f.raw
        .as_deref()
        .and_then(parse::parse)
        .unwrap_or_else(|| parse::ParsedMessage {
            subject: "(unparseable message)".into(),
            ..Default::default()
        })
}

/// [`ingest`] of an already parsed message plus its Gmail label changes queued in
/// `imap_queue`, all in one transaction. `rules`: enabled smart rules read once per chunk
/// (`None`: read here).
pub fn ingest_queued(
    conn: &mut Connection,
    cfg: &Config,
    f: &FetchedMessage,
    parsed: parse::ParsedMessage,
    backfill: bool,
    rules: Option<&[CompiledRule]>,
    now: i64,
) -> DbResult<Ingested> {
    in_savepoint(conn, |c| {
        let out = ingest_parsed(c, cfg, f, parsed, backfill, rules)?;
        if let Some(lc) = &out.labels {
            let op = imap_queue::Op::Labels {
                uids: lc.uids.clone(),
                add: lc.add.clone(),
                remove: lc.remove.clone(),
            };
            imap_queue::push(c, Some(out.gm_thrid), &op, now)?;
        }
        for op in &out.ops {
            imap_queue::push_gmail_op(c, op.clone(), now)?;
        }
        Ok(out)
    })
}

/// Run `f` inside one savepoint (a transaction at top level): all or nothing.
fn in_savepoint<T>(
    conn: &mut Connection,
    f: impl FnOnce(&mut Connection) -> DbResult<T>,
) -> DbResult<T> {
    conn.execute_batch("SAVEPOINT ingest_msg")?;
    match f(conn) {
        Ok(v) => {
            conn.execute_batch("RELEASE ingest_msg")?;
            Ok(v)
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK TO ingest_msg; RELEASE ingest_msg");
            Err(e)
        }
    }
}

fn ingest_parsed(
    conn: &mut Connection,
    cfg: &Config,
    f: &FetchedMessage,
    parsed: parse::ParsedMessage,
    backfill: bool,
    rules: Option<&[CompiledRule]>,
) -> DbResult<Ingested> {
    let gm_thrid = f.gm_thrid as i64;
    let gm_msgid = f.gm_msgid as i64;
    let known = threads::message_exists(conn, gm_msgid)?;
    // Mine only with proof (Gmail `\Sent` or an outbox Message-ID); a bare own `From`
    // is forged and triaged like a stranger's mail (X7).
    let own_from = cfg.is_own_address(&parsed.from_addr);
    let own = own_from && thread_state::sent_by_me(conn, &f.labels, &parsed.message_id)?;
    let forged = own_from && !own;
    let current: Option<Container> =
        threads::get_thread(conn, gm_thrid)?.and_then(|t| t.container.parse().ok());
    let label_container = f.labels.iter().find_map(|l| Container::from_gmail_label(l));
    let in_inbox = f.labels.iter().any(|l| is_inbox(l));
    let reopen =
        !known && in_inbox && label_container.is_none() && current == Some(Container::Done);
    let prior = if reopen { None } else { current };

    // Own mail whose recipients (To + Cc; Bcc is not parsed) are all my addresses.
    let to_self = own
        && !known
        && !(parsed.to_addrs.is_empty() && parsed.cc_addrs.is_empty())
        && parsed
            .to_addrs
            .iter()
            .chain(&parsed.cc_addrs)
            .all(|a| cfg.is_own_address(a));
    let mut suggest_feed = false;
    // A pitch that triage put in Feed joins the "Pitches" stack (below).
    let mut pitch = false;
    let container = if known {
        current.or(label_container).unwrap_or(Container::Done)
    } else if backfill && prior.is_none() && (label_container.is_some() || !in_inbox) {
        label_container.unwrap_or(Container::Done)
    } else if to_self && !backfill && prior.is_none() && label_container.is_none() {
        // Mail to myself, in any folder: a to-do (marked after the upsert, below).
        Container::Done
    } else if own && in_inbox && prior.is_none() && label_container.is_none() {
        // Mail I sent to myself (or from another own address) that Gmail put in the Inbox:
        // something to act on, not archived like plain sent mail.
        Container::NeedsAnswer
    } else if forged && prior.is_none() && label_container.is_none() {
        // Claims to be me: never trusted by a sender rule for my own address.
        Container::Screener
    } else {
        let d = decide(
            conn,
            &parsed.from_addr,
            prior.or(label_container),
            own,
            parsed.list_unsubscribe,
        )?;
        suggest_feed = d.suggest_feed;
        if prior.is_none() && label_container.is_none() && !backfill {
            let m = machine_facts(conn, cfg, &parsed, now_unix())?;
            let c = crate::triage::machine::redirect(d.container, m);
            pitch = m.pitch && c == Container::Feed;
            c
        } else {
            d.container
        }
    };

    let downloadable: Vec<parse::AttachmentMeta> = parsed
        .attachments
        .iter()
        .filter(|a| parse::is_downloadable(a))
        .cloned()
        .collect();
    // A pending label rename / delete: Gmail's answer may still carry the old name.
    let mut stored_labels = f.labels.clone();
    crate::db::projects::guard_labels(conn, &mut stored_labels)?;
    let nm = NewMessage {
        gm_msgid,
        gm_thrid,
        imap_uid: f.uid,
        message_id_header: parsed.message_id,
        in_reply_to: parsed.in_reply_to,
        references_header: parsed.references,
        from_addr: parsed.from_addr,
        from_name: parsed.from_name,
        to_addrs: parsed.to_addrs,
        cc_addrs: parsed.cc_addrs,
        subject: parsed.subject,
        body_text: parsed.body_text,
        body_html_clean: parsed.body_html_clean,
        labels: stored_labels,
        is_read: f.is_seen(),
        has_attachments: parsed.has_attachments,
        has_ics: parsed.has_ics,
        received_at: f.internal_date.or(parsed.date).unwrap_or_else(now_unix),
        headers: parsed.headers,
    };
    let inserted = threads::upsert_message(conn, &nm, container)?;
    // Size for the Gmail size labels (migration 042): RFC822.SIZE, else the raw length.
    let size = f.size.or_else(|| {
        f.raw
            .as_deref()
            .filter(|r| !client::is_stub(r))
            .map(|r| r.len() as u64)
    });
    if let Some(n) = size {
        crate::db::size_labels::set_size(conn, gm_msgid, n)?;
    }
    if inserted {
        // The sent copy of a mail composed with a project: label its thread.
        crate::db::projects::apply_at_ingest(conn, gm_thrid, &nm.message_id_header)?;
    }
    if f.flags.iter().any(|x| x.eq_ignore_ascii_case("\\Flagged")) {
        // Per-message star (fix WP-4); a message that arrives starred pins its thread now.
        conn.execute(
            "UPDATE messages SET flagged = 1 WHERE gm_msgid = ?1",
            [gm_msgid],
        )?;
        if inserted {
            conn.execute(
                "UPDATE threads SET pinned = 1 WHERE gm_thrid = ?1 AND pinned = 0",
                [gm_thrid],
            )?;
        }
    }
    // New mail from someone else on a deleted thread brings it back, as in Gmail (a
    // reported-spam thread stays hidden; see `trash::revive`).
    if inserted && !own && !backfill {
        crate::db::trash::revive(conn, gm_thrid)?;
    }
    if let Some(ics) = parsed.ics.as_deref() {
        crate::ics::store(conn, gm_msgid, ics)?;
    }
    if !downloadable.is_empty() {
        crate::db::attachments::set(conn, gm_msgid, &downloadable)?;
    }
    if suggest_feed {
        threads::set_suggest_feed(conn, gm_thrid, true)?;
    }
    let (group, dev) = if own {
        (None, false)
    } else {
        classify_message(conn, cfg, &nm, container, suggest_feed, !known)?
    };
    let group = if pitch && group.is_none() {
        let g = crate::triage::pitch::group();
        wf::set_group(conn, gm_thrid, Some(&g))?;
        Some(g)
    } else {
        group
    };
    let container_changed = current.is_some_and(|c| c != container);
    if container_changed {
        threads::set_container(conn, gm_thrid, container)?;
    }

    let mut labels = if container_changed && !reopen {
        let (add, remove) = thread_move_delta(current, container);
        Some(LabelChange {
            uids: threads::thread_uids(conn, gm_thrid)?,
            add,
            remove,
        })
    } else {
        let (add, remove) = label_delta(container, &f.labels);
        (!add.is_empty() || !remove.is_empty()).then(|| LabelChange {
            uids: vec![f.uid],
            add,
            remove,
        })
    };
    if backfill && let Some(lc) = labels.as_mut() {
        lc.remove.retain(|l| !is_inbox(l));
        if lc.add.is_empty() && lc.remove.is_empty() {
            labels = None;
        }
    }
    // Smart rules: live mail only (never rewrite history during backfill / search).
    let mut container = container;
    let mut container_changed = container_changed;
    let mut ops = Vec::new();
    // Dev mail: label the thread in Gmail once (live mail only, never during backfill).
    if dev && inserted && !backfill {
        let label = cfg.dev.label.trim().to_string();
        if !wf::thread_labels(conn, gm_thrid)?.contains(&label) {
            let e = smart::Effects {
                add_labels: vec![label],
                ..Default::default()
            };
            if let Some(applied) = wf::apply_effects(conn, gm_thrid, &e)? {
                ops.extend(applied.ops);
            }
        }
    }
    if inserted && !backfill && !own {
        let loaded;
        let rules: &[CompiledRule] = match rules {
            Some(r) => r,
            None => {
                loaded = smart_rules::load_enabled(conn)?;
                &loaded
            }
        };
        if !rules.is_empty() {
            let mut labels_now = wf::thread_labels(conn, gm_thrid)?;
            labels_now.extend(
                nm.labels
                    .iter()
                    .filter(|l| super::labels::is_user_label(l))
                    .cloned(),
            );
            let to: Vec<String> = nm.to_addrs.iter().chain(&nm.cc_addrs).cloned().collect();
            let notice_kind: Option<String> = conn.query_row(
                "SELECT notice_kind FROM threads WHERE gm_thrid = ?1",
                [gm_thrid],
                |r| r.get(0),
            )?;
            let input = RuleInput {
                from_addr: &nm.from_addr,
                from_name: &nm.from_name,
                to: &to,
                subject: &nm.subject,
                headers: &nm.headers,
                group_key: group.as_ref().map(|g| g.key.as_str()),
                labels: &labels_now,
                kind: notice_kind.as_deref(),
            };
            let (effects, hits) = smart::evaluate(rules, &input);
            let effects = effects.with_dev_label(&cfg.dev.label);
            let now = crate::db::now_unix();
            for r in rules.iter().filter(|r| hits.contains(&r.id)) {
                crate::db::rule_runs::insert(
                    conn,
                    now,
                    r.id,
                    "ingest",
                    gm_thrid,
                    Some(nm.gm_msgid),
                    &nm.from_addr,
                    &nm.subject,
                    &r.actions,
                )?;
            }
            if !effects.is_empty()
                && let Some(applied) = wf::apply_effects(conn, gm_thrid, &effects)?
            {
                tracing::debug!(gm_thrid, ?hits, "smart rules applied");
                if let Some(c) = applied.container.or(effects.container) {
                    container = c;
                }
                container_changed |= applied.container_changed;
                ops.extend(applied.ops);
            }
        }
    }
    if inserted && !backfill {
        let st = thread_state::on_new_message(conn, gm_thrid, own)?;
        ops.extend(st.ops);
        if let Some(c) = st.container {
            container = c;
        }
        container_changed |= st.container_changed;
        if to_self
            && prior.is_none()
            && label_container.is_none()
            && let Some(todo_ops) = thread_state::set_todo(conn, gm_thrid, true, None)?
        {
            ops.extend(todo_ops);
            container = Container::Done;
        }
        if !own {
            // After `on_new_message`, which clears a reminder when new mail arrives.
            deadline_reminder(conn, &nm, container)?;
        }
    }
    Ok(Ingested {
        gm_thrid,
        inserted,
        container,
        container_changed,
        labels,
        ops,
    })
}

/// What [`crate::triage::machine::redirect`] needs to know about a new message.
fn machine_facts(
    conn: &Connection,
    cfg: &Config,
    p: &parse::ParsedMessage,
    now: i64,
) -> DbResult<crate::triage::machine::Machine> {
    let facts = Facts {
        from_addr: &p.from_addr,
        subject: &p.subject,
        body: &p.body_text,
        headers: &p.headers,
        bulk_hint: false,
    };
    let day = crate::workflow::deadline::find(&p.subject, &p.body_text, now);
    // A receipt or order from `info@` / `invoice+…@` is machine mail too.
    let role = crate::workflow::notice::role_transactional(&facts);
    let automated = crate::workflow::is_automated(&facts);
    let bulk = facts.is_bulk();
    // Round 3: someone I never wrote to. A notice from them (order, receipt, terms) is
    // machine mail; a group mail without me in To / Cc or a pitch is not a question to me.
    let me = cfg.own_addresses();
    let stranger = !crate::db::contacts::wrote_to_addr(conn, &me, &p.from_addr)?;
    let notice = if stranger && !automated {
        crate::workflow::notice::stranger_notice(&facts)
    } else {
        None
    };
    let person = stranger && !automated && !bulk;
    Ok(crate::triage::machine::Machine {
        automated: automated || role.is_some() || notice.is_some(),
        bulk,
        kind: crate::workflow::notice::kind(&facts).or(role).or(notice),
        deadline: day.is_some(),
        due_soon: day.is_some_and(|d| crate::workflow::deadline::remind_at(d, now).is_none()),
        bcc: person
            && crate::triage::machine::bcc_only(p.to_addrs.iter().chain(&p.cc_addrs), |a| {
                cfg.is_own_address(a)
            }),
        pitch: person && crate::triage::pitch::is_pitch(&p.subject, &p.body_text),
    })
}

/// Machine mail with a deadline that sits outside the open lists (Records, Feed) gets a
/// reminder the morning before: it comes back to Needs answer, flagged, when it matters.
fn deadline_reminder(conn: &Connection, nm: &NewMessage, container: Container) -> DbResult<()> {
    if !matches!(container, Container::PaperTrail | Container::Feed) {
        return Ok(());
    }
    let facts = Facts {
        from_addr: &nm.from_addr,
        subject: &nm.subject,
        body: &nm.body_text,
        headers: &nm.headers,
        bulk_hint: false,
    };
    if !crate::workflow::is_automated(&facts) || facts.is_bulk() {
        return Ok(());
    }
    let now = now_unix();
    let at = crate::workflow::deadline::find(&nm.subject, &nm.body_text, now)
        .and_then(|d| crate::workflow::deadline::remind_at(d, now));
    if let Some(at) = at {
        crate::db::thread_state::set_reminder(conn, nm.gm_thrid, at, now)?;
    }
    Ok(())
}

/// Set the thread's stack (when this message yields one) and raise `needs_action`
/// for a new message that asks for it. Returns the message's group and whether it is dev mail.
fn classify_message(
    conn: &Connection,
    cfg: &Config,
    nm: &NewMessage,
    container: Container,
    suggest_feed: bool,
    new_message: bool,
) -> DbResult<(Option<crate::workflow::Group>, bool)> {
    let engine = cfg.engine();
    let facts = Facts {
        from_addr: &nm.from_addr,
        subject: &nm.subject,
        body: &nm.body_text,
        headers: &nm.headers,
        bulk_hint: nm.headers.is_empty() && (container == Container::Feed || suggest_feed),
    };
    let group = engine.classify(&facts);
    crate::db::notice::record(
        conn,
        nm.gm_thrid,
        nm.received_at,
        crate::workflow::notice::kind(&facts),
    )?;
    if let Some(g) = &group {
        wf::set_group(conn, nm.gm_thrid, Some(g))?;
    }
    if new_message && container != Container::Done && engine.needs_action(&facts, group.as_ref()) {
        wf::set_needs_action(conn, nm.gm_thrid, true)?;
    }
    let dev = engine.is_dev(&facts, group.as_ref());
    if dev {
        wf::set_dev_auto(conn, nm.gm_thrid, true)?;
    }
    Ok((group, dev))
}

/// Apply `CHANGEDSINCE` results to known messages. A message carrying a `c/*`
/// label that differs from its thread's container moves the thread (Gmail-side
/// move), except threads in `skip` (a local move is still queued). Returns the
/// threads that changed.
pub fn apply_flag_changes(
    conn: &mut Connection,
    changed: &[FetchedMessage],
    skip: &std::collections::HashSet<i64>,
) -> DbResult<Vec<i64>> {
    apply_flag_changes_since(conn, changed, skip, i64::MAX)
}

/// [`apply_flag_changes`] for a fetch started at `since` (unix ms): a message whose own star
/// STORE was accepted at or after `since` keeps its stored star (the answer may predate it).
pub fn apply_flag_changes_since(
    conn: &mut Connection,
    changed: &[FetchedMessage],
    skip: &std::collections::HashSet<i64>,
    since: i64,
) -> DbResult<Vec<i64>> {
    let tx = conn.transaction()?;
    let mut out: Vec<i64> = Vec::new();
    for f in changed {
        // A pending label rename / delete: the answer may still carry the old name.
        let mut labels = f.labels.clone();
        crate::db::projects::guard_labels(&tx, &mut labels)?;
        if !threads::update_message_flags(&tx, f.gm_msgid as i64, &labels, f.is_seen())? {
            continue;
        }
        let thrid = f.gm_thrid as i64;
        let label_containers: Vec<Container> = labels
            .iter()
            .filter_map(|l| Container::from_gmail_label(l))
            .collect();
        if let Some(current) =
            threads::get_thread(&tx, thrid)?.and_then(|t| t.container.parse::<Container>().ok())
            && !label_containers.is_empty()
            && !label_containers.contains(&current)
            && !skip.contains(&thrid)
        {
            threads::set_container(&tx, thrid, label_containers[0])?;
        }
        if !out.contains(&thrid) {
            out.push(thrid);
        }
    }
    // A star set or cleared in Gmail pins / unpins the thread: `messages.flagged` keeps each
    // message's star, the thread is pinned while any message is starred. Messages with a
    // queued `\Flagged` row, or whose star STORE was accepted after this fetch started, keep
    // their stored star: Gmail's answer is stale for them.
    let queued = queued_star_uids(&tx)?;
    let mut dirty: Vec<i64> = Vec::new();
    for f in changed {
        let thrid = f.gm_thrid as i64;
        if !out.contains(&thrid) || queued.contains(&f.uid) {
            continue;
        }
        let star = f.flags.iter().any(|x| x.eq_ignore_ascii_case("\\Flagged"));
        let n = tx.execute(
            "UPDATE messages SET flagged = ?2 WHERE gm_msgid = ?1 AND flagged != ?2 AND star_at < ?3",
            rusqlite::params![f.gm_msgid as i64, star, since],
        )?;
        if n > 0 && !dirty.contains(&thrid) {
            dirty.push(thrid);
        }
    }
    for thrid in dirty {
        tx.execute(
            "UPDATE threads SET pinned = EXISTS
               (SELECT 1 FROM messages WHERE gm_thrid = ?1 AND flagged = 1)
             WHERE gm_thrid = ?1",
            [thrid],
        )?;
    }
    tx.commit()?;
    Ok(out)
}

/// UIDs named by a live (not parked) queued `\Flagged` flag row.
fn queued_star_uids(conn: &Connection) -> DbResult<std::collections::HashSet<u32>> {
    let mut stmt = conn.prepare(
        "SELECT cmd FROM imap_queue
         WHERE json_extract(cmd, '$.type') = 'flags' AND cmd LIKE '%Flagged%' AND tries < ?1",
    )?;
    let cmds: Vec<String> = stmt
        .query_map([imap_queue::MAX_TRIES], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(cmds
        .iter()
        .filter_map(|c| serde_json::from_str::<imap_queue::Op>(c).ok())
        .flat_map(|op| op.uids().to_vec())
        .collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn draft_alive_query_is_quoted_and_safe() {
        assert_eq!(
            super::draft_alive_query("<a@x>").as_deref(),
            Some("HEADER Message-ID \"<a@x>\" DRAFT")
        );
        assert_eq!(super::draft_alive_query("<a\r\nb>"), None);
        assert_eq!(super::draft_alive_query(" "), None);
    }

    use super::*;
    use crate::db::Db;
    use crate::db::rules::{RuleAction, upsert_rule};

    fn cfg() -> Config {
        Config::from_toml_str("[gmail]\nusername = \"me@gmail.com\"\n").unwrap()
    }

    fn fetched(uid: u32, msgid: u64, thrid: u64, from: &str, labels: &[&str]) -> FetchedMessage {
        fetched_to(uid, msgid, thrid, from, "me@gmail.com", labels)
    }

    fn fetched_to(
        uid: u32,
        msgid: u64,
        thrid: u64,
        from: &str,
        to: &str,
        labels: &[&str],
    ) -> FetchedMessage {
        let raw = format!(
            "From: {from}\r\nTo: {to}\r\nSubject: s{msgid}\r\nMessage-ID: <{msgid}@t>\r\n\r\nbody {msgid}\r\n"
        );
        FetchedMessage {
            uid,
            gm_msgid: msgid,
            gm_thrid: thrid,
            labels: labels.iter().map(|s| s.to_string()).collect(),
            flags: vec![],
            internal_date: Some(1000 + i64::from(uid)),
            modseq: None,
            raw: Some(raw.into_bytes()),
            size: None,
        }
    }

    fn fetched_subject(uid: u32, thrid: u64, from: &str, subject: &str) -> FetchedMessage {
        let mut f = fetched(uid, u64::from(uid) + 9000, thrid, from, &["\\Inbox"]);
        let raw = format!(
            "From: {from}\r\nTo: me@gmail.com\r\nSubject: {subject}\r\nMessage-ID: <{uid}@m>\r\n\r\nHello\r\n"
        );
        f.raw = Some(raw.into_bytes());
        f
    }

    #[test]
    fn machine_mail_from_an_allowed_sender_skips_needs_answer() {
        use crate::db::rules::{RuleAction, upsert_rule};
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        let (y, m, d) = crate::calendar::civil_from_days(now_unix() / 86_400 + 10);
        let due = format!("{y:04}-{m:02}-{d:02}");
        db.with_conn(|c| {
            upsert_rule(c, "@google.com", RuleAction::Allow, Container::NeedsAnswer)?;
            let put = |c: &mut Connection, uid, thrid, from: &str, subject: &str| {
                ingest(c, &cfg, &fetched_subject(uid, thrid, from, subject), false)
                    .map(|r| r.container)
            };
            // A no-reply notice: Records.
            let r = put(
                c,
                1,
                10,
                "googleplay-noreply@google.com",
                "Your Google One subscription will be canceled",
            )?;
            assert_eq!(r, Container::PaperTrail);
            // A person at the same domain: Needs answer, as the rule says.
            assert_eq!(
                put(c, 2, 20, "anna@google.com", "Lunch?")?,
                Container::NeedsAnswer
            );
            // A login code is wanted now: stays.
            assert_eq!(
                put(
                    c,
                    3,
                    30,
                    "no-reply@google.com",
                    "Your verification code is 482913"
                )?,
                Container::NeedsAnswer
            );
            // A deadline: Records plus a reminder the morning before.
            let subject = format!("Action needed (by {due}): renew your domain");
            assert_eq!(
                put(c, 4, 40, "no-reply@google.com", &subject)?,
                Container::PaperTrail
            );
            let st = thread_state::get(c, 40)?.unwrap();
            let at = st.remind_at.expect("deadline reminder");
            assert_eq!(at % 86_400, 7 * 3600);
            assert_eq!(at / 86_400, now_unix() / 86_400 + 9);
            assert_eq!(thread_state::get(c, 10)?.unwrap().remind_at, None);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn receipts_from_role_addresses_skip_needs_answer() {
        use crate::db::rules::{RuleAction, upsert_rule};
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            upsert_rule(c, "@stripe.com", RuleAction::Allow, Container::NeedsAnswer)?;
            upsert_rule(
                c,
                "@druck.example",
                RuleAction::Allow,
                Container::NeedsAnswer,
            )?;
            let put = |c: &mut Connection, uid, thrid, from: &str, subject: &str| {
                ingest(c, &cfg, &fetched_subject(uid, thrid, from, subject), false)
                    .map(|r| r.container)
            };
            assert_eq!(
                put(
                    c,
                    1,
                    10,
                    "invoice+statements+acct_1@stripe.com",
                    "Your receipt from ACME LIMITED #2057-1076"
                )?,
                Container::PaperTrail
            );
            assert_eq!(
                put(
                    c,
                    2,
                    20,
                    "info@druck.example",
                    "Ihre Bestellung 392741 bei DRUCK"
                )?,
                Container::PaperTrail
            );
            // The same role address writing back about something: Needs answer.
            assert_eq!(
                put(c, 3, 30, "info@druck.example", "Frage zu Ihren Druckdaten")?,
                Container::NeedsAnswer
            );
            Ok(())
        })
        .unwrap();
    }

    fn raw_mail(
        uid: u32,
        thrid: u64,
        from: &str,
        to: &str,
        subject: &str,
        body: &str,
    ) -> FetchedMessage {
        let mut f = fetched(uid, u64::from(uid) + 9000, thrid, from, &["\\Inbox"]);
        let raw = format!(
            "From: {from}\r\nTo: {to}\r\nSubject: {subject}\r\nMessage-ID: <{uid}@r3>\r\n\r\n{body}\r\n"
        );
        f.raw = Some(raw.into_bytes());
        f
    }

    #[test]
    fn round3_strangers_notices_group_mail_and_pitches_skip_needs_answer() {
        use crate::db::rules::{RuleAction, upsert_rule};
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            for d in ["@service.example", "@church.example", "@friend.example"] {
                upsert_rule(c, d, RuleAction::Allow, Container::NeedsAnswer)?;
            }
            let me = "me@gmail.com";
            let put = |c: &mut Connection, uid, thrid, from: &str, to: &str, subject: &str, body: &str| {
                ingest(c, &cfg, &raw_mail(uid, thrid, from, to, subject, body), false)
            };
            // A terms notice from support@ of a service I never wrote to: Records.
            let r = put(c, 1, 10, "support@service.example", me,
                "We're updating our Terms of Service, effective January 28", "Summary")?;
            assert_eq!(r.container, Container::PaperTrail);
            // A group mail where I am only in Bcc: Feed.
            let r = put(c, 2, 20, "leader@church.example", "a@x.example, b@y.example",
                "Registration opens soon", "Dear parents,")?;
            assert_eq!(r.container, Container::Feed);
            // A pitch from a stranger, let in or not: Feed, in the Pitches stack.
            let r = put(c, 3, 30, "maker@startup.example", me,
                "One for the tools section", "Hi, I built a tool.")?;
            assert_eq!(r.container, Container::Feed);
            assert_eq!(r_group(c, 30)?.as_deref(), Some(crate::triage::pitch::GROUP_KEY));
            // Someone I write to: the same mails stay where the rule puts them.
            let mut sent = fetched_to(4, 9100, 40, me, "pal@friend.example", &["\\Sent"]);
            sent.raw = Some(format!(
                "From: {me}\r\nTo: pal@friend.example\r\nSubject: hi\r\nMessage-ID: <s4@r3>\r\n\r\nhi\r\n"
            ).into_bytes());
            ingest(c, &cfg, &sent, false)?;
            let r = put(c, 5, 50, "pal@friend.example", "a@x.example, b@y.example",
                "Would this fit a future issue?", "You are in Bcc")?;
            assert_eq!(r.container, Container::NeedsAnswer);
            let r = put(c, 6, 60, "pal@friend.example", me,
                "Änderung unserer AGB", "Kurz")?;
            assert_eq!(r.container, Container::NeedsAnswer);
            Ok(())
        })
        .unwrap();
    }

    fn r_group(c: &Connection, thrid: i64) -> DbResult<Option<String>> {
        Ok(c.query_row(
            "SELECT group_key FROM threads WHERE gm_thrid = ?1",
            [thrid],
            |r| r.get(0),
        )?)
    }

    #[test]
    fn oversized_message_is_ingested_as_header_and_stub() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        let mut f = fetched(1, 11, 100, "friend@home.org", &["\\Inbox"]);
        f.raw = Some(client::stub_message(
            b"From: friend@home.org\r\nTo: me@gmail.com\r\nSubject: huge\r\nMessage-ID: <h@t>\r\n\r\n",
            Some(40 * 1024 * 1024),
        ));
        db.with_conn(|c| {
            ingest(c, &cfg, &f, false)?;
            let body: String = c.query_row(
                "SELECT COALESCE(body_text, '') FROM messages WHERE gm_msgid = 11",
                [],
                |r| r.get(0),
            )?;
            assert!(body.contains("Message too large"), "{body}");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn label_deltas() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            label_delta(Container::Feed, &l(&["\\Inbox", "c/screener"])),
            (l(&["c/feed"]), l(&["c/screener", "\\Inbox"]))
        );
        assert_eq!(
            label_delta(Container::PaperTrail, &l(&["\\Inbox", "c/paper-trail"])),
            (vec![], l(&["\\Inbox"]))
        );
        assert_eq!(
            label_delta(Container::Waiting, &l(&["\\Inbox", "c/waiting"])),
            (vec![], vec![])
        );
        assert_eq!(
            label_delta(Container::Feed, &l(&["c/feed"])),
            (vec![], vec![])
        );
        assert_eq!(
            label_delta(Container::Done, &l(&["\\Inbox", "c/waiting", "Work"])),
            (vec![], l(&["c/waiting", "\\Inbox"]))
        );
        let (add, remove) = thread_move_delta(Some(Container::Feed), Container::Done);
        assert!(add.is_empty() && remove.len() == 6 && remove.contains(&"\\Inbox".to_string()));
        // Feed and Records are outside the Gmail inbox, like Done.
        let (add, remove) = thread_move_delta(Some(Container::Done), Container::Feed);
        assert_eq!(add, l(&["c/feed"]));
        assert!(remove.contains(&"\\Inbox".to_string()) && remove.len() == 5);
        let (add, remove) = thread_move_delta(Some(Container::Waiting), Container::Feed);
        assert_eq!(add, l(&["c/feed"]));
        assert!(remove.contains(&"\\Inbox".to_string()) && remove.len() == 5);
        // Back into an inbox container: `\Inbox` returns.
        let (add, _) = thread_move_delta(Some(Container::PaperTrail), Container::NeedsAnswer);
        assert_eq!(add, l(&["c/needs-answer", "\\Inbox"]));
        let (add, _) = thread_move_delta(Some(Container::Feed), Container::Waiting);
        assert_eq!(add, l(&["c/waiting", "\\Inbox"]));
        let (add, remove) = thread_move_delta(Some(Container::Screener), Container::Waiting);
        assert_eq!(add, l(&["c/waiting"]));
        assert!(!remove.contains(&"\\Inbox".to_string()));
    }

    #[test]
    fn ingest_new_mail_ends_snooze() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "friend@home.org", &["\\Inbox"]),
                false,
            )?;
            thread_state::snooze(c, 100, 9_999_999_999)?;
            assert!(thread_state::get(c, 100)?.unwrap().snoozed_until.is_some());
            // Own mail (a reply sent from here) keeps the snooze.
            ingest(
                c,
                &cfg,
                &fetched(2, 12, 100, "me@gmail.com", &["\\Sent"]),
                false,
            )?;
            assert!(thread_state::get(c, 100)?.unwrap().snoozed_until.is_some());
            let out = ingest(
                c,
                &cfg,
                &fetched(3, 13, 100, "friend@home.org", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(thread_state::get(c, 100)?.unwrap(), Default::default());
            assert!(
                out.ops
                    .iter()
                    .any(|o| matches!(o, GmailOp::Labels { remove, .. }
                if remove.iter().any(|l| l == thread_state::SNOOZED_LABEL)))
            );
            assert!(!wf::thread_labels(c, 100)?.iter().any(|l| l == "Snoozed"));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn ingest_mutes_new_mail() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "friend@home.org", &["\\Inbox"]),
                false,
            )?;
            thread_state::set_muted(c, 100, true)?;
            let out = ingest(
                c,
                &cfg,
                &fetched(2, 12, 100, "friend@home.org", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(out.container, Container::Done);
            assert_eq!(threads::get_thread(c, 100)?.unwrap().container, "done");
            assert_eq!(threads::get_thread(c, 100)?.unwrap().unread_count, 0);
            assert!(
                out.ops
                    .iter()
                    .any(|o| matches!(o, GmailOp::Flags { uids, add, .. }
                if add.iter().any(|f| f == "\\Seen") && uids.contains(&2)))
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn connection_vs_tagged_errors() {
        use async_imap::error::Error as E;
        let fatal = |e: anyhow::Error| is_connection_error(&e);
        assert!(!fatal(E::No("[TRYCREATE]".into()).into()));
        assert!(!fatal(E::Bad("syntax".into()).into()));
        assert!(!fatal(E::Append.into()));
        assert!(!fatal(anyhow::Error::new(client::Rejected("NO".into()))));
        assert!(!fatal(
            anyhow::Error::new(client::Rejected("x".into())).context("STORE")
        ));
        assert!(fatal(E::ConnectionLost.into()));
        assert!(fatal(
            E::Io(std::io::Error::from(std::io::ErrorKind::BrokenPipe)).into()
        ));
        assert!(fatal(
            anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::UnexpectedEof))
                .context("fetch")
        ));
    }

    #[test]
    fn sent_copy_search() {
        assert_eq!(
            sent_copy_query("<abc@d.com>").as_deref(),
            Some("HEADER Message-ID \"<abc@d.com>\" X-GM-LABELS \\Sent")
        );
        assert_eq!(sent_copy_query(""), None);
        assert_eq!(sent_copy_query("<a\r\nb>"), None);
        assert_eq!(sent_copy_query("<\u{e9}@x>"), None);
    }

    #[test]
    fn abandoned_append_is_skipped() {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let cmd = ImapCommand::AppendSent {
            raw: vec![1],
            outbox_id: "o".into(),
            message_id: "<m@x>".into(),
            ack: Some(tx),
        };
        assert!(!is_abandoned(&cmd));
        drop(rx);
        assert!(is_abandoned(&cmd));
        let no_ack = ImapCommand::AppendSent {
            raw: vec![1],
            outbox_id: "o".into(),
            message_id: "<m@x>".into(),
            ack: None,
        };
        assert!(!is_abandoned(&no_ack));
    }

    #[test]
    fn ingest_persists_feed_hint() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            let mut f = fetched(1, 11, 500, "news@letter.com", &["\\Inbox"]);
            let raw = String::from_utf8(f.raw.take().unwrap()).unwrap();
            f.raw = Some(format!("List-Unsubscribe: <mailto:u@letter.com>\r\n{raw}").into_bytes());
            let r = ingest(c, &cfg, &f, false)?;
            assert_eq!(r.container, Container::Screener);
            assert!(threads::get_thread(c, 500)?.unwrap().suggest_feed);
            // Plain unknown sender: no hint.
            ingest(
                c,
                &cfg,
                &fetched(2, 12, 501, "who@x.com", &["\\Inbox"]),
                false,
            )?;
            assert!(!threads::get_thread(c, 501)?.unwrap().suggest_feed);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn ingest_own_mail_triage() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        let todo_prev = |c: &Connection, t: i64| -> Option<String> {
            c.query_row(
                "SELECT todo_prev FROM threads WHERE gm_thrid = ?1",
                [t],
                |r| r.get(0),
            )
            .unwrap()
        };
        db.with_conn(|c| {
            // To myself in the Inbox: a to-do (Done + `To do` label, back to Needs answer).
            let r = ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "me@gmail.com", &["\\Inbox", "\\Sent"]),
                false,
            )?;
            assert_eq!(r.container, Container::Done);
            assert_eq!(threads::get_thread(c, 100)?.unwrap().container, "done");
            assert!(thread_state::get(c, 100)?.unwrap().todo);
            assert_eq!(todo_prev(c, 100).as_deref(), Some("needs-answer"));
            assert!(!r.ops.is_empty());
            // To myself, Sent only: also a to-do.
            ingest(
                c,
                &cfg,
                &fetched(2, 12, 200, "me@gmail.com", &["\\Sent"]),
                false,
            )?;
            assert!(thread_state::get(c, 200)?.unwrap().todo);
            assert_eq!(todo_prev(c, 200).as_deref(), Some("needs-answer"));
            // To myself reopening a plain Done thread: a to-do.
            threads::set_container(c, 100, Container::Done)?;
            ingest(
                c,
                &cfg,
                &fetched(3, 13, 300, "friend@home.org", &["\\Sent"]),
                false,
            )?;
            threads::set_container(c, 300, Container::Done)?;
            ingest(
                c,
                &cfg,
                &fetched(4, 14, 300, "me@gmail.com", &["\\Inbox", "\\Sent"]),
                false,
            )?;
            assert!(thread_state::get(c, 300)?.unwrap().todo);
            // Own mail to someone else in the Inbox: Needs answer.
            let r = ingest(
                c,
                &cfg,
                &fetched_to(
                    5,
                    15,
                    500,
                    "me@gmail.com",
                    "you@x.org",
                    &["\\Inbox", "\\Sent"],
                ),
                false,
            )?;
            assert_eq!(r.container, Container::NeedsAnswer);
            assert!(!thread_state::get(c, 500)?.is_some_and(|s| s.todo));
            // My reply in an existing Waiting thread keeps its container.
            threads::set_container(c, 500, Container::Waiting)?;
            let r = ingest(
                c,
                &cfg,
                &fetched(6, 16, 500, "me@gmail.com", &["\\Sent"]),
                false,
            )?;
            assert_eq!(r.container, Container::Waiting);
            // Sent to others, starting a thread: Done, no to-do.
            let r = ingest(
                c,
                &cfg,
                &fetched_to(7, 17, 700, "me@gmail.com", "you@x.org", &["\\Sent"]),
                false,
            )?;
            assert_eq!(r.container, Container::Done);
            assert!(!thread_state::get(c, 700)?.is_some_and(|s| s.todo));
            // Backfill of mail to myself is not marked.
            ingest(
                c,
                &cfg,
                &fetched(8, 18, 800, "me@gmail.com", &["\\Sent"]),
                true,
            )?;
            assert!(!thread_state::get(c, 800)?.is_some_and(|s| s.todo));
            Ok(())
        })
        .unwrap();
    }

    /// C5 (X7): an own `From` without Gmail's `\Sent` label or an outbox Message-ID is
    /// forged: Screener, not "mine", and a muted thread stays muted.
    #[test]
    fn ingest_forged_own_from_goes_to_screener() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            let r = ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "me@gmail.com", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(r.container, Container::Screener);
            // A forged own reply on a muted thread is archived like any other mail.
            ingest(
                c,
                &cfg,
                &fetched(2, 12, 200, "friend@home.org", &["\\Inbox"]),
                false,
            )?;
            thread_state::set_muted(c, 200, true)?;
            let r = ingest(
                c,
                &cfg,
                &fetched(3, 13, 200, "me@gmail.com", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(r.container, Container::Done);
            assert!(thread_state::get(c, 200)?.unwrap().muted);
            assert_eq!(threads::get_thread(c, 200)?.unwrap().unread_count, 0);
            Ok(())
        })
        .unwrap();
    }

    /// C5: real sent mail is mine, by `\Sent` or by a Message-ID from the outbox.
    #[test]
    fn ingest_real_sent_mail_is_mine() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            // Sent from Gmail: Done.
            let r = ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "me@gmail.com", &["\\Sent"]),
                false,
            )?;
            assert_eq!(r.container, Container::Done);
            // Sent from here (e.g. via Resend): the Message-ID is in the outbox, so a copy
            // without `\Sent` keeps the thread's container like my own reply.
            ingest(
                c,
                &cfg,
                &fetched(2, 12, 200, "friend@home.org", &["\\Inbox"]),
                false,
            )?;
            threads::set_container(c, 200, Container::Waiting)?;
            let payload = r#"{"from":"me@gmail.com","from_name":"","to":[],"cc":[],"bcc":[],
                "subject":"","text":"","html":null,"message_id":"<13@t>","in_reply_to":null,
                "references":[],"attachments":[]}"#;
            crate::db::outbox::enqueue(c, "me@gmail.com", payload, 0)?;
            assert!(thread_state::sent_by_me(c, &[], "<13@t>")?);
            assert!(!thread_state::sent_by_me(c, &[], "<14@t>")?);
            let r = ingest(c, &cfg, &fetched(3, 13, 200, "me@gmail.com", &[]), false)?;
            assert_eq!(r.container, Container::Waiting);
            Ok(())
        })
        .unwrap();
    }

    /// C5: mail to myself written in Gmail web carries `\Inbox` and `\Sent`: a to-do (Done + `To do`).
    #[test]
    fn ingest_mail_to_myself_from_gmail_web() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            let r = ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "me@gmail.com", &["\\Inbox", "\\Sent"]),
                false,
            )?;
            assert_eq!(r.container, Container::Done);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn ingest_triages_and_syncs_labels() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            // Unknown sender, live → screener + label added.
            let r = ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "x@new.com", &["\\Inbox"]),
                false,
            )?;
            assert!(r.inserted);
            assert_eq!(r.container, Container::Screener);
            assert_eq!(
                r.labels,
                Some(LabelChange {
                    uids: vec![1],
                    add: vec!["c/screener".into()],
                    remove: vec![]
                })
            );
            // Re-ingest same message: no duplicate, label already present → no STORE.
            let r = ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "x@new.com", &["\\Inbox", "c/screener"]),
                false,
            )?;
            assert!(!r.inserted && r.labels.is_none());

            // Thread in waiting, reply from other party → needs-answer, whole thread relabeled.
            threads::set_container(c, 100, Container::Waiting)?;
            let r = ingest(
                c,
                &cfg,
                &fetched(2, 12, 100, "x@new.com", &["\\Inbox"]),
                false,
            )?;
            assert!(r.container_changed);
            assert_eq!(r.container, Container::NeedsAnswer);
            let lc = r.labels.unwrap();
            assert_eq!(lc.uids, vec![1, 2]);
            assert_eq!(lc.add, vec!["c/needs-answer"]);
            assert!(lc.remove.contains(&"c/waiting".to_string()));

            // Block rule → done, Inbox removed.
            upsert_rule(c, "@spam.biz", RuleAction::Block, Container::Feed)?;
            let r = ingest(
                c,
                &cfg,
                &fetched(3, 13, 300, "a@spam.biz", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(r.container, Container::Done);
            assert_eq!(r.labels.unwrap().remove, vec!["\\Inbox"]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn backfill_respects_gmail_state() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            // Archived, no c/* label → done, nothing to store.
            let r = ingest(c, &cfg, &fetched(1, 11, 100, "x@a.com", &[]), true)?;
            assert_eq!((r.container, r.labels), (Container::Done, None));
            // Existing c/* label wins over triage.
            let r = ingest(
                c,
                &cfg,
                &fetched(2, 12, 200, "x@a.com", &["\\Inbox", "c/feed"]),
                true,
            )?;
            assert_eq!((r.container, r.labels), (Container::Feed, None));
            // In Inbox without container label → triaged (screener).
            let r = ingest(c, &cfg, &fetched(3, 13, 300, "x@a.com", &["\\Inbox"]), true)?;
            assert_eq!(r.container, Container::Screener);
            assert_eq!(threads::get_thread(c, 300)?.unwrap().last_message_at, 1003);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn inbox_message_reopens_done_thread_without_archiving() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            // Backfill: older archived message first → thread done.
            let r = ingest(c, &cfg, &fetched(1, 11, 100, "x@a.com", &[]), true)?;
            assert_eq!(r.container, Container::Done);
            // Later message of the same thread still in the Inbox (unread) → triaged,
            // c/screener added, \Inbox never removed.
            let r = ingest(c, &cfg, &fetched(2, 12, 100, "x@a.com", &["\\Inbox"]), true)?;
            assert_eq!(r.container, Container::Screener);
            let lc = r.labels.unwrap();
            assert_eq!((lc.uids, lc.add), (vec![2], vec!["c/screener".to_string()]));
            assert!(lc.remove.is_empty());
            let t = threads::get_thread(c, 100)?.unwrap();
            assert_eq!((t.container.as_str(), t.unread_count), ("screener", 2));
            // Live: a new Inbox reply to a done thread resurfaces it, never archives it.
            threads::set_container(c, 100, Container::Done)?;
            upsert_rule(c, "x@a.com", RuleAction::Allow, Container::NeedsAnswer)?;
            let r = ingest(
                c,
                &cfg,
                &fetched(3, 13, 100, "x@a.com", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(r.container, Container::NeedsAnswer);
            assert!(!r.labels.unwrap().remove.iter().any(|l| l == "\\Inbox"));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn backfill_never_removes_inbox() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            upsert_rule(c, "@spam.biz", RuleAction::Block, Container::Feed)?;
            let r = ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "a@spam.biz", &["\\Inbox"]),
                true,
            )?;
            assert_eq!((r.container, r.labels), (Container::Done, None));
            threads::set_container(c, 200, Container::Feed)?;
            ingest(c, &cfg, &fetched(2, 12, 200, "x@a.com", &["c/feed"]), true)?;
            let r = ingest(
                c,
                &cfg,
                &fetched(3, 13, 200, "a@spam.biz", &["\\Inbox"]),
                true,
            )?;
            assert_eq!(r.container, Container::Done);
            assert!(!r.labels.unwrap().remove.iter().any(|l| is_inbox(l)));
            Ok(())
        })
        .unwrap();
    }

    fn with_headers(mut f: FetchedMessage, headers: &str, body: &str) -> FetchedMessage {
        let raw = String::from_utf8(f.raw.take().unwrap()).unwrap();
        let (head, _) = raw.split_once("\r\n\r\n").unwrap();
        f.raw = Some(format!("{headers}{head}\r\n\r\n{body}\r\n").into_bytes());
        f
    }

    #[test]
    fn ingest_groups_and_flags_needs_action() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            let f = with_headers(
                fetched(1, 11, 100, "notifications@github.com", &["\\Inbox"]),
                "List-ID: o/r <r.o.github.com>\r\nX-GitHub-Reason: review_requested\r\n",
                "please review",
            );
            ingest(c, &cfg, &f, false)?;
            let t = wf::thread_info(c, 100)?.unwrap();
            assert_eq!(t.group.unwrap().key, "github:o/r");
            assert!(t.needs_action);
            // Subscribed notification: grouped, no action needed.
            let f = with_headers(
                fetched(2, 12, 200, "notifications@github.com", &["\\Inbox"]),
                "List-ID: o/r <r.o.github.com>\r\nX-GitHub-Reason: subscribed\r\n",
                "merged",
            );
            ingest(c, &cfg, &f, false)?;
            let t = wf::thread_info(c, 200)?.unwrap();
            assert_eq!(
                (t.group.unwrap().key.as_str(), t.needs_action),
                ("github:o/r", false)
            );
            // Personal mail: no group; stored headers kept.
            ingest(
                c,
                &cfg,
                &fetched(3, 13, 300, "friend@home.org", &["\\Inbox"]),
                false,
            )?;
            assert!(wf::thread_info(c, 300)?.unwrap().group.is_none());
            let h: String = c.query_row(
                "SELECT headers_json FROM messages WHERE gm_msgid = 13",
                [],
                |r| r.get(0),
            )?;
            assert!(h.contains("\"message-id\""));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn ingest_logs_rule_runs() {
        use crate::db::rule_runs::{self, Range};
        use crate::db::smart_rules::{RuleInput as Def, create};
        use crate::workflow::smart::Action;
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            let rule = create(
                c,
                &Def {
                    name: "Letters".into(),
                    enabled: true,
                    conditions: serde_json::from_str(
                        r#"{"conditions":[{"field":"from","op":"starts_with","value":"news@"}]}"#,
                    )
                    .unwrap(),
                    actions: vec![Action::Archive],
                },
            )
            .unwrap();
            ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "other@x.example", &["\\Inbox"]),
                false,
            )?;
            ingest(
                c,
                &cfg,
                &fetched(2, 12, 200, "news@x.example", &["\\Inbox"]),
                false,
            )?;
            let all = Range {
                since: 0,
                until: i64::MAX,
            };
            let runs = rule_runs::list(c, all, None, 10, 0)?;
            assert_eq!(runs.len(), 1);
            assert_eq!(
                (
                    runs[0].rule_id,
                    runs[0].gm_thrid,
                    runs[0].gm_msgid,
                    runs[0].source.as_str()
                ),
                (rule.id, 200, Some(12), "ingest")
            );
            assert_eq!(runs[0].rule_name, "Letters");
            assert_eq!(runs[0].from_addr, "news@x.example");
            assert_eq!(runs[0].actions, vec![Action::Archive]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn dev_mail_is_flagged_and_labeled_once() {
        use crate::db::smart_rules::{RuleInput as Def, create};
        use crate::workflow::smart::Action;
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        let dev_labels = |r: &Ingested| {
            r.ops
                .iter()
                .filter(
                    |o| matches!(o, GmailOp::Labels { add, .. } if add == &vec!["Dev".to_string()]),
                )
                .count()
        };
        db.with_conn(|c| {
            // Backfill: flagged, never labeled.
            let r = ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "builds@circleci.com", &["\\Inbox"]),
                true,
            )?;
            assert_eq!(dev_labels(&r), 0);
            assert_eq!(wf::dev_threads(c, 10)?.len(), 1);
            // New live message in that thread: labeled lazily, once.
            let r = ingest(
                c,
                &cfg,
                &fetched(2, 12, 100, "builds@circleci.com", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(dev_labels(&r), 1);
            assert_eq!(wf::thread_labels(c, 100)?, vec!["Dev"]);
            let r = ingest(
                c,
                &cfg,
                &fetched(3, 13, 100, "builds@circleci.com", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(dev_labels(&r), 0, "already labeled");
            // Personal mail: untouched; a smart rule moves it by hand (label once).
            create(
                c,
                &Def {
                    name: "to dev".into(),
                    enabled: true,
                    conditions: serde_json::from_str(
                        r#"{"conditions":[{"field":"from","value":"@home.org"}]}"#,
                    )
                    .unwrap(),
                    actions: vec![Action::MoveToDev],
                },
            )
            .unwrap();
            let r = ingest(
                c,
                &cfg,
                &fetched(4, 14, 200, "friend@home.org", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(dev_labels(&r), 1);
            assert_eq!(wf::dev_threads(c, 10)?.len(), 2);
            let off = Config::from_toml_str(
                "[gmail]\nusername = \"me@gmail.com\"\n[dev]\nenabled = false\n",
            )
            .unwrap();
            let r = ingest(
                c,
                &off,
                &fetched(5, 15, 300, "builds@circleci.com", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(dev_labels(&r), 0);
            assert_eq!(wf::dev_threads(c, 10)?.len(), 2);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn smart_rules_apply_to_live_mail_only() {
        use crate::db::smart_rules::{RuleInput as Def, create};
        use crate::workflow::smart::Action;
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            create(
                c,
                &Def {
                    name: "news".into(),
                    enabled: true,
                    conditions: serde_json::from_str(
                        r#"{"conditions":[{"field":"from","value":"@letter.com"}]}"#,
                    )
                    .unwrap(),
                    actions: vec![
                        Action::AddLabel { label: "News".into() },
                        Action::Archive,
                        Action::MarkRead,
                    ],
                },
            )
            .unwrap();
            // Backfill: untouched.
            let r = ingest(c, &cfg, &fetched(1, 11, 100, "a@letter.com", &["\\Inbox"]), true)?;
            assert!(r.ops.is_empty());
            assert_eq!(r.container, Container::Screener);
            // Live: archived, labeled, read; Gmail ops emitted.
            let r = ingest(c, &cfg, &fetched(2, 12, 200, "b@letter.com", &["\\Inbox"]), false)?;
            assert_eq!(r.container, Container::Done);
            assert_eq!(r.ops.len(), 3);
            assert!(matches!(&r.ops[0], GmailOp::Labels { add, .. } if add == &vec!["News".to_string()]));
            assert!(matches!(&r.ops[1], GmailOp::Labels { remove, .. } if remove.iter().any(|l| l == "\\Inbox")));
            assert!(matches!(&r.ops[2], GmailOp::Flags { uids, .. } if uids == &vec![2]));
            let t = wf::thread_info(c, 200)?.unwrap();
            assert_eq!((t.thread.container.as_str(), t.thread.unread_count), ("done", 0));
            assert_eq!(t.labels, vec!["News"]);
            // Non-matching sender: no ops.
            let r = ingest(c, &cfg, &fetched(3, 13, 300, "x@other.com", &["\\Inbox"]), false)?;
            assert!(r.ops.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn spam_rows_from_fetch() {
        let f = fetched(5, 55, 500, "Spammer <s@spam.biz>", &["\\Spam"]);
        let r = spam_row(&f, 9);
        assert_eq!((r.gm_msgid, r.uid, r.uid_validity), (55, 5, 9));
        assert_eq!(
            (r.from_addr.as_str(), r.subject.as_str()),
            ("s@spam.biz", "s55")
        );
        assert_eq!(r.snippet, "body 55");
    }

    #[test]
    fn flag_changes_update_and_pull_moves() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "x@a.com", &["\\Inbox", "c/feed"]),
                true,
            )?;
            let mut f = fetched(1, 11, 100, "x@a.com", &["c/paper-trail"]);
            f.flags = vec!["\\Seen".into()];
            f.raw = None;
            let unknown = fetched(9, 99, 900, "x@a.com", &[]);
            assert_eq!(
                apply_flag_changes(c, &[f, unknown], &Default::default())?,
                vec![100]
            );
            let t = threads::get_thread(c, 100)?.unwrap();
            assert_eq!(t.container, "paper-trail");
            assert_eq!(t.unread_count, 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn drafts_are_recognised() {
        let mut f = fetched(1, 11, 100, "me@gmail.com", &["\\Draft"]);
        assert!(is_draft(&f));
        f.labels.clear();
        assert!(!is_draft(&f));
        f.flags.push("\\Draft".into());
        assert!(is_draft(&f));
    }

    #[test]
    fn ingest_queued_is_one_transaction_and_queues_label_stores() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            // New live mail in the Inbox gets its container label: one queued row.
            let f = fetched(1, 11, 100, "x@a.com", &["\\Inbox"]);
            let out = ingest_queued(c, &cfg, &f, parse_fetched(&f), false, Some(&[]), 5)?;
            assert!(out.inserted && out.labels.is_some());
            assert!(c.is_autocommit(), "transaction left open");
            let rows = imap_queue::due(c, 5, 10)?;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].gm_thrid, Some(100));
            // A failure anywhere rolls the whole message back (no half-ingested thread).
            c.execute_batch(
                "CREATE TRIGGER boom BEFORE INSERT ON imap_queue BEGIN SELECT RAISE(ABORT, 'boom'); END;",
            )?;
            let g = fetched(2, 22, 200, "y@b.com", &["\\Inbox"]);
            assert!(ingest_queued(c, &cfg, &g, parse_fetched(&g), false, Some(&[]), 5).is_err());
            assert!(c.is_autocommit());
            assert!(threads::get_thread(c, 200)?.is_none());
            assert!(!threads::message_exists(c, 22)?);
            assert_eq!(imap_queue::count(c)?, 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn idle_wait_is_cut_short_by_a_due_row() {
        let nine = Duration::from_secs(540);
        assert_eq!(idle_wait(nine, None, 100), nine);
        assert_eq!(idle_wait(nine, Some(220), 100), Duration::from_secs(120));
        assert_eq!(idle_wait(nine, Some(50), 100), Duration::from_secs(1));
        assert_eq!(idle_wait(nine, Some(100_000), 100), nine);
        // Worst case for a half-open socket: re-issue + DONE answer (keepalive is faster).
        let t = Timing::default();
        assert!(t.idle + t.done <= Duration::from_secs(10 * 60));
    }

    #[test]
    fn flag_changes_keep_container_of_threads_with_a_queued_move() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "x@a.com", &["\\Inbox", "c/feed"]),
                true,
            )?;
            threads::set_container(c, 100, Container::NeedsAnswer)?;
            let mut f = fetched(1, 11, 100, "x@a.com", &["c/feed"]);
            f.flags = vec!["\\Seen".into()];
            f.raw = None;
            let cmd = ImapCommand::SetLabels {
                gm_thrid: Some(100),
                uids: vec![],
                add: vec!["c/needs-answer".into()],
                remove: vec!["c/feed".into()],
            };
            // The skip set comes from the durable queue (v20 WP-B).
            imap_queue::push_gmail_op(c, cmd.durable().unwrap(), 0)?;
            let skip = imap_queue::queued_label_threads(c)?;
            assert_eq!(
                apply_flag_changes(c, std::slice::from_ref(&f), &skip)?,
                vec![100]
            );
            let t = threads::get_thread(c, 100)?.unwrap();
            assert_eq!((t.container.as_str(), t.unread_count), ("needs-answer", 0));
            // Without the queued move the stale label wins.
            apply_flag_changes(c, &[f], &Default::default())?;
            assert_eq!(threads::get_thread(c, 100)?.unwrap().container, "feed");
            Ok(())
        })
        .unwrap();
    }

    fn star_change(on: bool) -> FetchedMessage {
        let mut f = fetched(1, 11, 100, "x@a.com", &["\\Inbox"]);
        f.flags = if on { vec!["\\Flagged".into()] } else { vec![] };
        f.raw = None;
        f
    }

    #[test]
    fn gmail_star_pins() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            ingest(c, &cfg, &fetched(1, 11, 100, "x@a.com", &["\\Inbox"]), true)?;
            apply_flag_changes(c, &[star_change(true)], &Default::default())?;
            assert!(threads::get_thread(c, 100)?.is_some());
            let pinned = |c: &Connection| {
                c.query_row("SELECT pinned FROM threads WHERE gm_thrid = 100", [], |r| {
                    r.get::<_, bool>(0)
                })
            };
            assert!(pinned(c)?);
            apply_flag_changes(c, &[star_change(false)], &Default::default())?;
            assert!(!pinned(c)?);
            // Two messages, star on the older: a change of the newer one alone keeps the pin.
            ingest(c, &cfg, &fetched(2, 12, 100, "x@a.com", &["\\Inbox"]), true)?;
            apply_flag_changes(c, &[star_change(true)], &Default::default())?;
            let mut newer = fetched(2, 12, 100, "x@a.com", &["\\Inbox"]);
            newer.raw = None;
            apply_flag_changes(c, &[newer], &Default::default())?;
            assert!(pinned(c)?, "an unstarred newer message does not unpin");
            Ok(())
        })
        .unwrap();
    }

    fn star_of(uid: u32, msgid: u64, on: bool) -> FetchedMessage {
        let mut f = fetched(uid, msgid, 100, "x@a.com", &["\\Inbox"]);
        f.flags = if on { vec!["\\Flagged".into()] } else { vec![] };
        f.raw = None;
        f
    }

    fn is_pinned(c: &Connection) -> DbResult<bool> {
        Ok(
            c.query_row("SELECT pinned FROM threads WHERE gm_thrid = 100", [], |r| {
                r.get(0)
            })?,
        )
    }

    /// Per-message `\Flagged`: an unstar seen in a batch that does not cover the whole
    /// thread still unpins once no message is starred.
    #[test]
    fn gmail_unstar_in_a_partial_batch_unpins() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            ingest(c, &cfg, &fetched(1, 11, 100, "x@a.com", &["\\Inbox"]), true)?;
            ingest(c, &cfg, &fetched(2, 12, 100, "x@a.com", &["\\Inbox"]), true)?;
            apply_flag_changes(c, &[star_of(1, 11, true)], &Default::default())?;
            assert!(is_pinned(c)?);
            // A read of the unstarred newer message alone keeps the pin.
            apply_flag_changes(c, &[star_of(2, 12, false)], &Default::default())?;
            assert!(is_pinned(c)?);
            // Unstar of the older message alone: no message is starred now.
            apply_flag_changes(c, &[star_of(1, 11, false)], &Default::default())?;
            assert!(
                !is_pinned(c)?,
                "unpinned without the whole thread in one batch"
            );
            Ok(())
        })
        .unwrap();
    }

    /// A message that arrives already starred pins its thread on the first sync that sees it
    /// (fix2 keys), also when the thread already holds unstarred mail; a later unstar unpins.
    #[test]
    fn newly_starred_message_pins_on_first_sync() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            ingest(c, &cfg, &star_of(1, 11, true), true)?;
            assert!(is_pinned(c)?, "starred on arrival");
            apply_flag_changes(c, &[star_of(1, 11, false)], &Default::default())?;
            assert!(!is_pinned(c)?);
            // A second, starred message joins an unpinned thread.
            ingest(c, &cfg, &fetched(2, 12, 100, "x@a.com", &["\\Inbox"]), true)?;
            assert!(!is_pinned(c)?);
            let mut third = fetched(3, 13, 100, "x@a.com", &["\\Inbox"]);
            third.flags = vec!["\\Flagged".into()];
            ingest(c, &cfg, &third, true)?;
            assert!(is_pinned(c)?, "new starred message in an existing thread");
            apply_flag_changes(c, &[star_of(3, 13, false)], &Default::default())?;
            assert!(!is_pinned(c)?);
            Ok(())
        })
        .unwrap();
    }

    /// A star STORE accepted after the CHANGEDSINCE fetch started: the fetch's flags may
    /// predate it, so they must not undo it.
    #[test]
    fn star_store_during_fetch_is_not_echoed_back() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            ingest(c, &cfg, &fetched(1, 11, 100, "x@a.com", &["\\Inbox"]), true)?;
            let since = imap_queue::now_ms();
            // Local set aside, STORE accepted while the fetch was in flight.
            let op = crate::db::thread_state::set_pinned(c, 100, true)?.unwrap();
            for o in op {
                imap_queue::push_gmail_op(c, o, 0)?;
            }
            let ids: Vec<i64> = c
                .prepare("SELECT id FROM imap_queue")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            imap_queue::done(c, &ids)?;
            // The fetch answer (taken before the STORE) shows no star.
            apply_flag_changes_since(c, &[star_of(1, 11, false)], &Default::default(), since)?;
            assert!(is_pinned(c)?, "stale unstar is ignored");
            // A later fetch sees Gmail's own unstar and unpins.
            let later = imap_queue::now_ms() + 1;
            apply_flag_changes_since(c, &[star_of(1, 11, false)], &Default::default(), later)?;
            assert!(!is_pinned(c)?);
            Ok(())
        })
        .unwrap();
    }

    /// Set aside, then a Gmail star change on another message arrives before the STORE ran:
    /// the recompute keeps the pin because the local star is on the newest message.
    #[test]
    fn local_set_aside_survives_other_message_star_change() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            ingest(c, &cfg, &fetched(1, 11, 100, "x@a.com", &["\\Inbox"]), true)?;
            ingest(c, &cfg, &fetched(2, 12, 100, "x@a.com", &["\\Inbox"]), true)?;
            for o in crate::db::thread_state::set_pinned(c, 100, true)?.unwrap() {
                imap_queue::push_gmail_op(c, o, 0)?;
            }
            // Gmail: the older message starred, then unstarred (queued row skips only uid 2).
            apply_flag_changes(c, &[star_of(1, 11, true)], &Default::default())?;
            apply_flag_changes(c, &[star_of(1, 11, false)], &Default::default())?;
            assert!(is_pinned(c)?, "local set-aside kept");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn gmail_star_skips_queued() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            ingest(c, &cfg, &fetched(1, 11, 100, "x@a.com", &["\\Inbox"]), true)?;
            crate::db::thread_state::set_pinned(c, 100, true)?;
            let op = imap_queue::Op::Flags {
                uids: vec![1],
                add: vec![],
                remove: vec!["\\Flagged".into()],
            };
            imap_queue::push(c, None, &op, 0)?;
            apply_flag_changes(c, &[star_change(false)], &Default::default())?;
            let p: bool =
                c.query_row("SELECT pinned FROM threads WHERE gm_thrid = 100", [], |r| {
                    r.get(0)
                })?;
            assert!(p, "queued flag row keeps the local pin");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn moved_sender_rule_routes_same_thread_and_new_threads() {
        use crate::db::rules::{Remembered, remember_sender};
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            upsert_rule(c, "a@letter.com", RuleAction::Allow, Container::NeedsAnswer)?;
            let r = ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "a@letter.com", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(r.container, Container::NeedsAnswer);
            // The move route: remember the sender, then set the container.
            assert!(matches!(
                remember_sender(c, "a@letter.com", Container::Feed)?,
                Remembered::Saved { .. }
            ));
            threads::set_container(c, 100, Container::Feed)?;
            let r = ingest(
                c,
                &cfg,
                &fetched(2, 12, 100, "a@letter.com", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(r.container, Container::Feed);
            let r = ingest(
                c,
                &cfg,
                &fetched(3, 13, 300, "a@letter.com", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(r.container, Container::Feed);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn moved_stack_rule_routes_new_live_mail_of_the_stack() {
        use crate::db::smart_rules::upsert_stack_rule;
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        let npm = |uid: u32, msgid: u64, thrid: u64| {
            let mut f = fetched(uid, msgid, thrid, "support@npmjs.com", &["\\Inbox"]);
            f.raw = Some(
                format!(
                    "From: support@npmjs.com\r\nTo: me@gmail.com\r\nSubject: Successfully published left-pad@1.{msgid}.0\r\nMessage-ID: <{msgid}@t>\r\n\r\nbody\r\n"
                )
                .into_bytes(),
            );
            f
        };
        db.with_conn(|c| {
            ingest(c, &cfg, &npm(1, 11, 100), false)?;
            let key = wf::thread_info(c, 100)?.unwrap().group.unwrap().key;
            assert_eq!(key, "npm:left-pad");
            upsert_stack_rule(c, &key, "Stack: npm → Feed", Container::Feed).unwrap();
            let r = ingest(c, &cfg, &npm(2, 12, 200), false)?;
            assert_eq!(r.container, Container::Feed);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn new_mail_untrashes_a_deleted_thread_but_not_spam() {
        use crate::db::trash;
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            ingest(
                c,
                &cfg,
                &fetched(1, 11, 100, "x@a.com", &["\\Inbox"]),
                false,
            )?;
            assert!(trash::trash(c, 100)?);
            // My own reply keeps it deleted.
            ingest(
                c,
                &cfg,
                &fetched(2, 12, 100, "me@gmail.com", &["\\Sent"]),
                false,
            )?;
            assert_eq!(trash::due(c, 0, i64::MAX / 2)?, vec![100]);
            // A reply from someone else brings it back (Gmail puts it in the Inbox).
            ingest(
                c,
                &cfg,
                &fetched(3, 13, 100, "x@a.com", &["\\Inbox"]),
                false,
            )?;
            assert!(trash::due(c, 0, i64::MAX / 2)?.is_empty());
            // Reported spam stays hidden.
            assert!(trash::trash_to(c, 100, MoveDest::Junk)?);
            ingest(
                c,
                &cfg,
                &fetched(4, 14, 100, "x@a.com", &["\\Inbox"]),
                false,
            )?;
            assert_eq!(trash::due(c, 0, i64::MAX / 2)?, vec![100]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn move_out_keeps_only_uids_of_the_thread() {
        let f = |uid, thrid| FetchedMessage {
            uid,
            gm_msgid: u64::from(uid),
            gm_thrid: thrid,
            ..Default::default()
        };
        // UID 3 was reused by another thread; UID 4 is gone; UID 9 was not asked for.
        let got = thread_uids_present(
            &[f(1, 100), f(2, 100), f(3, 200), f(9, 100)],
            &[1, 2, 3, 4],
            100,
        );
        assert_eq!(got, vec![1, 2]);
    }

    #[tokio::test]
    async fn absorb_failure_keeps_the_change_in_memory_and_counts_it() {
        let db = Db::open_in_memory().unwrap();
        let cfg = Arc::new(cfg());
        let (ui_tx, _) = tokio::sync::broadcast::channel(4);
        let (imap_tx, _rx) = mpsc::channel(4);
        let state = AppState {
            senders: Arc::new(crate::sender::SenderRegistry::new(cfg.identities.clone())),
            cfg,
            db,
            ui_tx,
            imap_tx,
        };
        // The insert fails (table gone); the parked count still reads from a stand-in.
        state
            .db
            .with_conn(|c| {
                c.execute_batch(
                    "ALTER TABLE imap_queue RENAME TO imap_queue_gone;
                     CREATE VIEW imap_queue AS SELECT * FROM imap_queue_gone;",
                )?;
                Ok(())
            })
            .unwrap();
        let before = imap_queue::absorb_failures();
        let cmds = vec![
            ImapCommand::SetFlags {
                uids: vec![1],
                add: vec!["\\Seen".into()],
                remove: vec![],
            },
            ImapCommand::Wake,
        ];
        let mut pending = VecDeque::new();
        absorb(&state, cmds, &mut pending).await.unwrap();
        assert_eq!(pending.len(), 1, "runs from memory");
        assert!(matches!(pending[0], ImapCommand::SetFlags { .. }));
        assert!(imap_queue::absorb_failures() > before);
        let problems = state
            .db
            .with_conn(|c| imap_queue::count_problems(c))
            .unwrap();
        assert!(problems >= 1, "counts in Sync problems");
        // Dropped while offline: settled, so the count goes back.
        fail_offline(pending.pop_front().unwrap());
        assert_eq!(imap_queue::absorb_failures(), before);
    }
}
