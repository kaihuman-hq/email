//! Task 1: backfill + delta sync + IDLE loop + `ImapCommand` consumer.
//!
//! Flow per connection: SELECT (CONDSTORE) All Mail → backfill (first run or
//! UIDVALIDITY reset) or delta by `last_uid` + `CHANGEDSINCE` flag refresh → loop
//! { run queued commands → IDLE until server data, timeout or a command }.
//! Commands are also serviced between FETCH chunks, so a long backfill does not
//! starve APPENDs and label moves. A tagged NO/BAD fails only that command;
//! I/O / connection errors drop the connection and reconnect with exponential backoff.

use std::collections::VecDeque;
use std::time::Duration;

use rusqlite::Connection;
use tokio::sync::mpsc;

use super::client::{self, FETCH_FLAGS, FETCH_FULL, FetchedMessage, ImapClient, ImapSession};
use super::labels::{INBOX, is_inbox};
use super::{ImapCommand, Mailboxes, parse};
use crate::config::Config;
use crate::db::threads::{self, NewMessage, SyncState};
use crate::db::{Container, DbResult, now_unix};
use crate::triage::rules::decide;
use crate::web::{AppState, UiEvent};

/// UIDs per FETCH during backfill/delta (bounds memory: full RFC 822 bodies).
const FETCH_CHUNK: usize = 50;
/// Max messages hydrated per deep search.
const SEARCH_LIMIT: usize = 100;
/// Re-issue IDLE before Gmail's ~30 min cutoff.
const IDLE_TIMEOUT: Duration = Duration::from_secs(25 * 60);
const BACKOFF_MIN: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(300);
/// Commands kept while offline; older label updates are dropped beyond this.
const MAX_PENDING: usize = 1000;

pub async fn run_sync(state: AppState, mut rx: mpsc::Receiver<ImapCommand>) {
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
    let client = ImapClient::new(&state.cfg.gmail);
    let mut pending: VecDeque<ImapCommand> = VecDeque::new();
    let mut backoff = BACKOFF_MIN;
    loop {
        let result = match state.cfg.gmail_app_password() {
            Ok(pw) => session_loop(&state, &client, &pw, &mut rx, &mut pending, &mut backoff).await,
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
        if !offline_wait(backoff, &mut rx, &mut pending).await {
            return;
        }
        backoff = (backoff * 2).min(BACKOFF_MAX);
    }
}

/// Sleep `dur` while accepting commands: label updates are queued for replay,
/// APPENDs and searches fail fast (the outbox retries APPEND; `sent_unarchived`).
/// Returns `false` when the channel closed.
async fn offline_wait(
    dur: Duration,
    rx: &mut mpsc::Receiver<ImapCommand>,
    pending: &mut VecDeque<ImapCommand>,
) -> bool {
    // Commands queued from a failed session: fail the ones that cannot wait.
    let queued: Vec<ImapCommand> = pending.drain(..).collect();
    for cmd in queued {
        queue_offline(cmd, pending);
    }
    let sleep = tokio::time::sleep(dur);
    tokio::pin!(sleep);
    loop {
        tokio::select! {
            _ = &mut sleep => return true,
            cmd = rx.recv() => match cmd {
                Some(cmd) => queue_offline(cmd, pending),
                None => return false,
            },
        }
    }
}

fn queue_offline(cmd: ImapCommand, pending: &mut VecDeque<ImapCommand>) {
    match cmd {
        ImapCommand::AppendSent { outbox_id, ack, .. } => {
            tracing::warn!(%outbox_id, "IMAP offline; APPEND failed");
            if let Some(ack) = ack {
                let _ = ack.send(Err("imap offline".into()));
            }
        }
        ImapCommand::SearchRaw { ack, .. } => {
            let _ = ack.send(Err("imap offline".into()));
        }
        cmd @ (ImapCommand::SetContainer { .. } | ImapCommand::SetFlags { .. }) => {
            if pending.len() >= MAX_PENDING {
                pending.pop_front();
            }
            pending.push_back(cmd);
        }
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
) -> anyhow::Result<()> {
    let mut s = client.connect(password).await?;
    let boxes = match client::resolve_mailboxes(&mut s).await {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "LIST failed; using default mailbox names");
            Mailboxes::default()
        }
    };
    tracing::info!(all = %boxes.all, sent = %boxes.sent, "resolved Gmail mailboxes");
    let all = boxes.all.clone();
    let (condstore, mailbox_modseq, uid_validity) = match s.select_condstore(&all).await {
        Ok(mb) => (true, mb.highest_modseq, mb.uid_validity.unwrap_or(0)),
        Err(e) => {
            tracing::debug!(error = %e, "SELECT (CONDSTORE) failed; plain SELECT");
            let mb = s.select(&all).await.inspect_err(
                |e| tracing::error!(mailbox = %all, error = %e, "SELECT mailbox failed"),
            )?;
            (false, None, mb.uid_validity.unwrap_or(0))
        }
    };
    *backoff = BACKOFF_MIN;
    tracing::info!(uid_validity, condstore, "IMAP connected");
    let mut sync = Syncer {
        state,
        condstore,
        uid_validity,
        boxes,
        rx,
        pending,
    };
    sync.initial(&mut s, mailbox_modseq).await?;

    loop {
        // 1. Run queued commands (before refresh, so Gmail reflects local moves).
        sync.run_commands(&mut s).await?;

        // 2. IDLE until the server reports something, the timeout hits, or a command arrives.
        let mut idle = s.idle();
        idle.init().await?;
        let (response, cmd) = {
            let (fut, stop) = idle.wait_with_timeout(IDLE_TIMEOUT);
            tokio::pin!(fut);
            tokio::select! {
                r = &mut fut => (r, None),
                c = sync.rx.recv() => {
                    drop(stop);
                    (fut.await, Some(c))
                }
            }
        };
        // Keep a received command even if IDLE teardown fails (replayed after reconnect).
        let closed = match cmd {
            Some(Some(cmd)) => {
                sync.pending.push_back(cmd);
                false
            }
            Some(None) => true,
            None => false,
        };
        let response = response?;
        s = idle.done().await?;
        if closed {
            let _ = s.logout().await;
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

/// An APPEND whose caller stopped waiting (ack timed out): running it later
/// would race the outbox's own APPEND retry and archive a duplicate copy.
pub fn is_abandoned(cmd: &ImapCommand) -> bool {
    matches!(cmd, ImapCommand::AppendSent { ack: Some(ack), .. } if ack.is_closed())
}

type CmdError = (anyhow::Error, Option<ImapCommand>);

struct Syncer<'a> {
    state: &'a AppState,
    condstore: bool,
    uid_validity: u32,
    boxes: Mailboxes,
    rx: &'a mut mpsc::Receiver<ImapCommand>,
    pending: &'a mut VecDeque<ImapCommand>,
}

impl Syncer<'_> {
    /// Drain the channel into `pending` and run everything queued. Errors only on
    /// connection-level failures (the failed command is re-queued when replayable).
    async fn run_commands(&mut self, s: &mut ImapSession) -> anyhow::Result<()> {
        while let Ok(cmd) = self.rx.try_recv() {
            self.pending.push_back(cmd);
        }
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
                let mut uids: Vec<u32> = s
                    .uid_search(format!("SINCE {since}"))
                    .await?
                    .into_iter()
                    .collect();
                uids.sort_unstable();
                tracing::info!(count = uids.len(), %since, "IMAP backfill");
                let mut st = SyncState {
                    uid_validity: self.uid_validity,
                    last_uid: 0,
                    highest_modseq: mailbox_modseq.unwrap_or(0),
                };
                self.save_state(st).await?;
                self.ingest_uids(s, &uids, true, &mut st).await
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
            let changed = client::uid_fetch(
                s,
                &format!("1:{}", st.last_uid),
                &format!(
                    "{} (CHANGEDSINCE {})",
                    self.items(FETCH_FLAGS),
                    st.highest_modseq
                ),
            )
            .await?;
            if !changed.is_empty() {
                tracing::debug!(count = changed.len(), "IMAP flag changes");
            }
            for f in &changed {
                st.highest_modseq = st.highest_modseq.max(f.modseq.unwrap_or(0));
            }
            let thrids = self
                .state
                .db
                .call(move |c| apply_flag_changes(c, &changed))
                .await?;
            for gm_thrid in thrids {
                let _ = self.state.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid });
            }
        }
        if let Some(m) = mailbox_modseq {
            st.highest_modseq = st.highest_modseq.max(m);
        }
        let mut uids: Vec<u32> = s
            .uid_search(format!("UID {}:*", st.last_uid.saturating_add(1)))
            .await?
            .into_iter()
            .filter(|u| *u > st.last_uid)
            .collect();
        uids.sort_unstable();
        self.save_state(st).await?;
        self.ingest_uids(s, &uids, false, &mut st).await
    }

    /// Fetch and ingest `uids` in chunks, advancing and saving the cursor per chunk.
    async fn ingest_uids(
        &mut self,
        s: &mut ImapSession,
        uids: &[u32],
        backfill: bool,
        st: &mut SyncState,
    ) -> anyhow::Result<()> {
        for chunk in uids.chunks(FETCH_CHUNK) {
            let fetched =
                client::uid_fetch(s, &client::uid_set(chunk), &self.items(FETCH_FULL)).await?;
            for f in fetched {
                st.last_uid = st.last_uid.max(f.uid);
                st.highest_modseq = st.highest_modseq.max(f.modseq.unwrap_or(0));
                self.ingest_one(s, f, backfill).await?;
            }
            if let Some(max) = chunk.iter().max() {
                st.last_uid = st.last_uid.max(*max);
            }
            self.save_state(*st).await?;
            // Service APPENDs / label moves between chunks (long backfills).
            self.run_commands(s).await?;
        }
        Ok(())
    }

    async fn ingest_one(
        &mut self,
        s: &mut ImapSession,
        f: FetchedMessage,
        backfill: bool,
    ) -> anyhow::Result<()> {
        let cfg = std::sync::Arc::clone(&self.state.cfg);
        let out = self
            .state
            .db
            .call(move |c| ingest(c, &cfg, &f, backfill))
            .await?;
        if let Some(change) = &out.labels
            && let Err(e) = client::store_labels(s, &change.uids, &change.add, &change.remove).await
        {
            tracing::warn!(gm_thrid = out.gm_thrid, error = %e, "syncing c/* label to Gmail failed");
            if is_connection_error(&e) {
                return Err(e);
            }
        }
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
            ImapCommand::SetContainer {
                gm_thrid,
                uids,
                add,
                remove,
            } => {
                let target = if uids.is_empty() {
                    match self
                        .state
                        .db
                        .call(move |c| threads::thread_uids(c, gm_thrid))
                        .await
                    {
                        Ok(u) => u,
                        Err(e) => {
                            tracing::warn!(gm_thrid, error = %e, "label sync: thread lookup failed");
                            return Ok(());
                        }
                    }
                } else {
                    uids.clone()
                };
                match client::store_labels(s, &target, &add, &remove).await {
                    Ok(()) => Ok(()),
                    Err(e) => {
                        tracing::warn!(gm_thrid, error = %format!("{e:#}"), "label STORE failed");
                        let retry = ImapCommand::SetContainer {
                            gm_thrid,
                            uids,
                            add,
                            remove,
                        };
                        fatal(e, Some(retry))
                    }
                }
            }
            ImapCommand::SetFlags { uids, add, remove } => {
                match client::store_flags(s, &uids, &add, &remove).await {
                    Ok(()) => Ok(()),
                    Err(e) => {
                        tracing::warn!(error = %format!("{e:#}"), "flag STORE failed");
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
                let res = self.append_once(s, &raw, &message_id).await;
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
                    let _ = ack.send(res.as_ref().map(|_| ()).map_err(|e| format!("{e:#}")));
                }
                match res {
                    Ok(_) => Ok(()),
                    Err(e) => fatal(e, None),
                }
            }
            ImapCommand::SearchRaw { query, ack } => {
                let res = self.search(s, &query).await;
                let reply = res.as_ref().map(Vec::clone).map_err(|e| format!("{e:#}"));
                let _ = ack.send(reply);
                match res {
                    Ok(_) => Ok(()),
                    Err(e) => fatal(e, None),
                }
            }
        }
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
            for f in client::uid_fetch(s, &client::uid_set(chunk), FETCH_FULL).await? {
                self.ingest_one(s, f, true).await?;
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
}

/// Gmail labels a message in `container` should have added / removed, given its
/// current `labels`. `done` = no `c/*` label and not in `\Inbox`.
pub fn label_delta(container: Container, labels: &[String]) -> (Vec<String>, Vec<String>) {
    let want = container.gmail_label();
    let has = |l: &str| labels.iter().any(|x| x == l);
    let add: Vec<String> = want.iter().filter(|l| !has(l)).cloned().collect();
    let mut remove: Vec<String> = labels
        .iter()
        .filter(|l| Container::from_gmail_label(l).is_some() && Some(*l) != want.as_ref())
        .cloned()
        .collect();
    if container == Container::Done && labels.iter().any(|l| is_inbox(l)) {
        remove.push(INBOX.to_string());
    }
    (add, remove)
}

/// Labels to add / remove when moving a whole thread from `prev` to `container`
/// (other messages' labels unknown, so every other `c/*` label is stripped).
/// `done` also removes `\Inbox`; leaving `done` adds it back.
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
    if container == Container::Done {
        remove.push(INBOX.to_string());
    } else if prev == Some(Container::Done) {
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
    let gm_thrid = f.gm_thrid as i64;
    let gm_msgid = f.gm_msgid as i64;
    let parsed = f
        .raw
        .as_deref()
        .and_then(parse::parse)
        .unwrap_or_else(|| parse::ParsedMessage {
            subject: "(unparseable message)".into(),
            ..Default::default()
        });
    let known = threads::message_exists(conn, gm_msgid)?;
    let current: Option<Container> =
        threads::get_thread(conn, gm_thrid)?.and_then(|t| t.container.parse().ok());
    let label_container = f.labels.iter().find_map(|l| Container::from_gmail_label(l));
    let in_inbox = f.labels.iter().any(|l| is_inbox(l));
    let reopen =
        !known && in_inbox && label_container.is_none() && current == Some(Container::Done);
    let prior = if reopen { None } else { current };

    let mut suggest_feed = false;
    let container = if known {
        current.or(label_container).unwrap_or(Container::Done)
    } else if backfill && prior.is_none() && (label_container.is_some() || !in_inbox) {
        label_container.unwrap_or(Container::Done)
    } else {
        let own = cfg.is_own_address(&parsed.from_addr);
        let d = decide(
            conn,
            &parsed.from_addr,
            prior.or(label_container),
            own,
            parsed.list_unsubscribe,
        )?;
        suggest_feed = d.suggest_feed;
        d.container
    };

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
        labels: f.labels.clone(),
        is_read: f.is_seen(),
        has_attachments: parsed.has_attachments,
        has_ics: parsed.has_ics,
        received_at: f.internal_date.or(parsed.date).unwrap_or_else(now_unix),
    };
    let inserted = threads::upsert_message(conn, &nm, container)?;
    if let Some(ics) = parsed.ics.as_deref() {
        crate::ics::store(conn, gm_msgid, ics)?;
    }
    if suggest_feed {
        threads::set_suggest_feed(conn, gm_thrid, true)?;
    }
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
    Ok(Ingested {
        gm_thrid,
        inserted,
        container,
        container_changed,
        labels,
    })
}

/// Apply `CHANGEDSINCE` results to known messages. A message carrying a `c/*`
/// label that differs from its thread's container moves the thread (Gmail-side
/// move). Returns the threads that changed.
pub fn apply_flag_changes(conn: &mut Connection, changed: &[FetchedMessage]) -> DbResult<Vec<i64>> {
    let tx = conn.transaction()?;
    let mut out: Vec<i64> = Vec::new();
    for f in changed {
        if !threads::update_message_flags(&tx, f.gm_msgid as i64, &f.labels, f.is_seen())? {
            continue;
        }
        let thrid = f.gm_thrid as i64;
        let label_containers: Vec<Container> = f
            .labels
            .iter()
            .filter_map(|l| Container::from_gmail_label(l))
            .collect();
        if let Some(current) =
            threads::get_thread(&tx, thrid)?.and_then(|t| t.container.parse::<Container>().ok())
            && !label_containers.is_empty()
            && !label_containers.contains(&current)
        {
            threads::set_container(&tx, thrid, label_containers[0])?;
        }
        if !out.contains(&thrid) {
            out.push(thrid);
        }
    }
    tx.commit()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::db::rules::{RuleAction, upsert_rule};

    fn cfg() -> Config {
        Config::from_toml_str("[gmail]\nusername = \"me@gmail.com\"\n").unwrap()
    }

    fn fetched(uid: u32, msgid: u64, thrid: u64, from: &str, labels: &[&str]) -> FetchedMessage {
        let raw = format!(
            "From: {from}\r\nTo: me@gmail.com\r\nSubject: s{msgid}\r\nMessage-ID: <{msgid}@t>\r\n\r\nbody {msgid}\r\n"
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
        }
    }

    #[test]
    fn label_deltas() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            label_delta(Container::Feed, &l(&["\\Inbox", "c/screener"])),
            (l(&["c/feed"]), l(&["c/screener"]))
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
        let (add, remove) = thread_move_delta(Some(Container::Done), Container::Feed);
        assert_eq!(add, l(&["c/feed", "\\Inbox"]));
        assert_eq!(remove.len(), 4);
        let (add, remove) = thread_move_delta(Some(Container::Waiting), Container::Feed);
        assert_eq!(add, l(&["c/feed"]));
        assert!(!remove.contains(&"\\Inbox".to_string()) && remove.len() == 4);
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
            assert_eq!(apply_flag_changes(c, &[f, unknown])?, vec![100]);
            let t = threads::get_thread(c, 100)?.unwrap();
            assert_eq!(t.container, "paper-trail");
            assert_eq!(t.unread_count, 0);
            Ok(())
        })
        .unwrap();
    }
}
