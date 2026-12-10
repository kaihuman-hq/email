//! Outbox worker (providers that save to Sent themselves, i.e. Gmail SMTP, skip the APPEND
//! and go straight to `sent`). Invariant (docs/phase1-plan.md): a row leaves `queued/sending`
//! as `sent` only when the provider send AND the IMAP APPEND both succeeded.
//! Provider ok is persisted as `sent_unarchived` ("append pending") BEFORE the APPEND,
//! so a crash mid-APPEND never re-sends; APPEND ok -> `sent`, failed -> stays
//! `sent_unarchived` and only the APPEND is retried (idempotent on the IMAP side), with
//! backoff ([`outbox::append_backoff_secs`]); after [`outbox::MAX_APPEND_TRIES`] the row is
//! listed as "Sent, but not filed in Gmail" until the user's Retry ([`outbox::refile`]).

use std::time::Duration;

use tokio::sync::oneshot;

use super::{OutgoingEmail, build_mime};
use crate::db::outbox::{self, OutboxRow, OutboxStatus};
use crate::db::outbox_attachments;
use crate::db::{self, DbResult};
use crate::imap::ImapCommand;
use crate::web::{AppState, UiEvent};

const POLL: Duration = Duration::from_secs(2);
/// Re-try pending Sent-Mail APPENDs every N polls (~30s).
const APPEND_RETRY_EVERY: u32 = 15;
const CLAIM_BATCH: i64 = 10;
/// How long a tick waits for the APPEND ack. An APPEND still running after this is skipped
/// (`is_abandoned`), and the sent-copy search makes the later retry idempotent.
pub(crate) const APPEND_TIMEOUT: Duration = Duration::from_secs(60);

pub async fn run_outbox_worker(state: AppState) {
    match state.db.call(|c| outbox::recover_stale_sending(c)).await {
        Ok(0) => {}
        Ok(n) => tracing::warn!(rows = n, "outbox: requeued rows stuck in `sending`"),
        Err(e) => tracing::error!(error = %e, "outbox: stale-row recovery failed"),
    }
    let mut n: u32 = 0;
    loop {
        if let Err(e) = tick(&state, db::now_unix(), APPEND_TIMEOUT).await {
            tracing::error!(error = %e, "outbox tick failed");
        }
        n = n.wrapping_add(1);
        if n.is_multiple_of(APPEND_RETRY_EVERY)
            && let Err(e) = retry_unarchived(&state, db::now_unix(), APPEND_TIMEOUT).await
        {
            tracing::error!(error = %e, "outbox APPEND retry pass failed");
        }
        tokio::time::sleep(POLL).await;
    }
}

fn emit(state: &AppState, id: &str, status: OutboxStatus) {
    // No subscribers is normal (no browser open); not an error.
    if state
        .ui_tx
        .send(UiEvent::OutboxStatus {
            id: id.to_string(),
            status,
        })
        .is_err()
    {
        tracing::debug!(%id, %status, "outbox status event: no listeners");
    }
}

/// Ask the IMAP task to APPEND `email` to Sent Mail and wait for its ack. `timeout`
/// covers both queueing (channel full) and the ack.
async fn append_sent(
    state: &AppState,
    email: &OutgoingEmail,
    outbox_id: &str,
    timeout: Duration,
) -> Result<(), String> {
    let raw = build_mime(email);
    // Write-ahead row (fix WP-4): the APPEND survives a full channel, offline time and a
    // restart; the worker drops the row once Gmail answered.
    let job = crate::db::imap_jobs::Job::AppendSent {
        outbox_id: outbox_id.to_string(),
        message_id: email.message_id.clone(),
    };
    let row = raw.clone();
    if let Err(e) = state
        .db
        .call(move |c| crate::db::imap_jobs::put(c, &job, Some(&row), db::now_unix()))
        .await
    {
        tracing::warn!(%outbox_id, error = %e, "APPEND row not stored; channel only");
    }
    let (tx, rx) = oneshot::channel();
    let cmd = ImapCommand::AppendSent {
        raw,
        outbox_id: outbox_id.to_string(),
        message_id: email.message_id.clone(),
        ack: Some(tx),
    };
    let run = async {
        state
            .imap_tx
            .send(cmd)
            .await
            .map_err(|_| "imap task is not running".to_string())?;
        rx.await
            .map_err(|_| "imap task dropped the APPEND ack".to_string())?
    };
    match tokio::time::timeout(timeout, run).await {
        Ok(r) => r,
        Err(_) => Err("APPEND timed out (IMAP queue full or no ack)".into()),
    }
}

/// Put the row's stored files into `email` (the payload JSON carries none).
async fn load_files(state: &AppState, id: &str, email: &mut OutgoingEmail) -> DbResult<()> {
    let id = id.to_string();
    email.attachments = state
        .db
        .call(move |c| outbox_attachments::load(c, &id))
        .await?;
    Ok(())
}

/// Claim due rows and process each one.
pub async fn tick(state: &AppState, now: i64, append_timeout: Duration) -> DbResult<usize> {
    let rows = state
        .db
        .call(move |c| outbox::claim_due(c, now, CLAIM_BATCH))
        .await?;
    let n = rows.len();
    for row in rows {
        emit(state, &row.id, OutboxStatus::Sending);
        process(state, row, now, append_timeout).await;
    }
    Ok(n)
}

async fn set<F>(state: &AppState, id: &str, what: &'static str, f: F) -> Option<OutboxStatus>
where
    F: FnOnce(&rusqlite::Connection) -> DbResult<OutboxStatus> + Send + 'static,
{
    match state.db.call(move |c| f(c)).await {
        Ok(s) => {
            emit(state, id, s);
            Some(s)
        }
        Err(e) => {
            tracing::error!(%id, error = %e, "outbox: failed to record {what}");
            None
        }
    }
}

/// `mark_sent` plus the compose project (`projects::apply_on_sent`) in one db call: a reply
/// labels its thread now. A project failure never fails the send.
async fn mark_sent_labeled(state: &AppState, id: &str) -> Option<OutboxStatus> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};
    let thread = Arc::new(AtomicI64::new(0));
    let (t2, id2) = (Arc::clone(&thread), id.to_string());
    let r = set(state, id, "sent", move |c| {
        outbox::mark_sent(c, &id2)?;
        match db::projects::apply_on_sent(c, &id2) {
            Ok(Some(t)) => t2.store(t, Ordering::SeqCst),
            Ok(None) => {}
            Err(e) => tracing::warn!(id = %id2, error = %e, "outbox: project label not applied"),
        }
        Ok(OutboxStatus::Sent)
    })
    .await;
    let t = thread.load(Ordering::SeqCst);
    if r.is_some() && t != 0 {
        let _ = state.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: t });
    }
    r
}

async fn fail(state: &AppState, id: &str, err: String) {
    tracing::error!(%id, error = %err, "outbox: permanent failure");
    let id2 = id.to_string();
    set(state, id, "failure", move |c| {
        outbox::mark_failed(c, &id2, &err)?;
        Ok(OutboxStatus::Failed)
    })
    .await;
}

async fn process(state: &AppState, row: OutboxRow, now: i64, append_timeout: Duration) {
    let id = row.id.clone();
    let mut email: OutgoingEmail = match serde_json::from_str(&row.payload_json) {
        Ok(e) => e,
        Err(e) => return fail(state, &id, format!("bad payload: {e}")).await,
    };
    if let Err(e) = load_files(state, &id, &mut email).await {
        // The row cannot go out without its files; the DB is local, so retrying is pointless.
        return fail(state, &id, format!("attachments unavailable: {e}")).await;
    }
    match state.senders.send(&email).await {
        Ok(res) => {
            tracing::info!(%id, provider_id = %res.provider_id, "outbox: provider accepted");
            if state.senders.saves_to_sent(&email.from) {
                // Gmail SMTP files the mail in Sent itself: no APPEND (it would
                // duplicate); the next IMAP sync ingests it. Go straight to final.
                let id2 = id.clone();
                mark_sent_labeled(state, &id2).await;
                return;
            }
            // Persist provider success before the APPEND: a crash while awaiting
            // the ack must not leave the row `sending` (requeued => double send).
            let (id2, pending) = (
                id.clone(),
                format!("append pending (provider id {})", res.provider_id),
            );
            if let Err(e) = state
                .db
                .call(move |c| outbox::mark_sent_unarchived(c, &id2, &pending))
                .await
            {
                tracing::error!(%id, error = %e, "outbox: failed to record provider success");
            }
            match append_sent(state, &email, &id, append_timeout).await {
                Ok(()) => {
                    mark_sent_labeled(state, &id).await;
                }
                Err(e) => {
                    tracing::warn!(%id, error = %e, "outbox: APPEND failed; will retry APPEND only");
                    let id2 = id.clone();
                    set(state, &id, "sent_unarchived", move |c| {
                        outbox::mark_append_failed(c, &id2, &e, now)?;
                        Ok(OutboxStatus::SentUnarchived)
                    })
                    .await;
                }
            }
        }
        Err(e) if e.is_retryable() => {
            let msg = e.to_string();
            tracing::warn!(%id, error = %msg, attempts = row.attempts + 1, "outbox: transient send error");
            let id2 = id.clone();
            set(state, &id, "retry", move |c| {
                Ok(outbox::mark_retry(c, &id2, &msg, now)?.unwrap_or(OutboxStatus::Failed))
            })
            .await;
        }
        Err(e) => fail(state, &id, e.to_string()).await,
    }
}

/// Outbox rows whose Sent-Mail APPEND is in flight (worker pass or the Retry button).
static APPENDING: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Holds an outbox row's APPEND slot; dropping it frees the slot.
pub(crate) struct AppendClaim(String);

impl Drop for AppendClaim {
    fn drop(&mut self) {
        let mut v = APPENDING.lock().unwrap_or_else(|e| e.into_inner());
        v.retain(|x| x != &self.0);
    }
}

/// Single flight per row: `None` while another pass is filing `id`.
pub(crate) fn append_claim(id: &str) -> Option<AppendClaim> {
    let mut v = APPENDING.lock().unwrap_or_else(|e| e.into_inner());
    if v.iter().any(|x| x == id) {
        return None;
    }
    v.push(id.to_string());
    Some(AppendClaim(id.to_string()))
}

/// Retry the Sent-Mail APPEND (never the provider send) for due `sent_unarchived` rows with
/// tries left; a failure backs the row off ([`outbox::mark_append_failed`]).
pub async fn retry_unarchived(
    state: &AppState,
    now: i64,
    append_timeout: Duration,
) -> DbResult<usize> {
    let rows = state
        .db
        .call(move |c| outbox::list_append_due(c, now))
        .await?;
    let mut done = 0;
    for row in rows {
        // Another pass is filing this row: skip it (no second APPEND, no double backoff).
        let Some(_claim) = append_claim(&row.id) else {
            continue;
        };
        // The row may have been filed between the listing and the claim.
        let id = row.id.clone();
        let still_due = state
            .db
            .call(move |c| Ok(outbox::list_append_due(c, now)?.iter().any(|r| r.id == id)))
            .await?;
        if !still_due {
            continue;
        }
        let mut email: OutgoingEmail = match serde_json::from_str(&row.payload_json) {
            Ok(e) => e,
            Err(e) => {
                tracing::error!(id = %row.id, error = %e, "outbox: unarchived row has bad payload");
                continue;
            }
        };
        if let Err(e) = load_files(state, &row.id, &mut email).await {
            tracing::error!(id = %row.id, error = %e, "outbox: attachments unavailable for APPEND");
            continue;
        }
        match append_sent(state, &email, &row.id, append_timeout).await {
            Ok(()) => {
                if mark_sent_labeled(state, &row.id).await.is_some() {
                    done += 1;
                }
            }
            Err(e) => {
                tracing::warn!(id = %row.id, error = %e, "outbox: APPEND retry failed");
                let id = row.id.clone();
                let tries = state
                    .db
                    .call(move |c| outbox::mark_append_failed(c, &id, &e, now))
                    .await?;
                if tries >= outbox::MAX_APPEND_TRIES {
                    tracing::error!(id = %row.id, tries, "outbox: Sent copy not filed; gave up");
                    emit(state, &row.id, OutboxStatus::SentUnarchived);
                }
            }
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::sync::{broadcast, mpsc};

    use super::*;
    use crate::config::{Config, Identity};
    use crate::db::Db;
    use crate::sender::testutil::sample;
    use crate::sender::{EmailSender, SendError, SendResult, SenderRegistry};

    struct Fake {
        seen: Arc<std::sync::Mutex<Vec<usize>>>,
        saves: bool,
        calls: Arc<AtomicUsize>,
        result: fn() -> Result<SendResult, SendError>,
    }
    #[async_trait::async_trait]
    impl EmailSender for Fake {
        fn saves_to_sent(&self) -> bool {
            self.saves
        }
        async fn send(&self, e: &OutgoingEmail) -> Result<SendResult, SendError> {
            self.seen.lock().unwrap().push(e.attachments.len());
            self.calls.fetch_add(1, Ordering::SeqCst);
            (self.result)()
        }
    }

    fn ok() -> Result<SendResult, SendError> {
        Ok(SendResult {
            provider_id: "p".into(),
            message_id: "<abc@domain-a.com>".into(),
        })
    }

    struct Harness {
        state: AppState,
        calls: Arc<AtomicUsize>,
        rx: broadcast::Receiver<UiEvent>,
        id: String,
        appends: Arc<AtomicUsize>,
        seen: Arc<std::sync::Mutex<Vec<usize>>>,
    }

    /// `append`: ack result of the fake IMAP task (None = drop the ack).
    fn harness(
        result: fn() -> Result<SendResult, SendError>,
        append: Option<Result<(), String>>,
    ) -> Harness {
        harness_with(result, append, false)
    }

    fn harness_with(
        result: fn() -> Result<SendResult, SendError>,
        append: Option<Result<(), String>>,
        saves: bool,
    ) -> Harness {
        let cfg = Config::from_toml_str(
            "[gmail]\nimap_host=\"h\"\nusername=\"u\"\n[providers.p]\ntype=\"resend\"\napi_key_env=\"K\"\n",
        )
        .unwrap();
        let db = Db::open_in_memory().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let seen: Arc<std::sync::Mutex<Vec<usize>>> = Arc::default();
        let mut reg = SenderRegistry::new(vec![Identity {
            email: "me@domain-a.com".into(),
            name: "Me".into(),
            provider: "p".into(),
            default: true,
            signature: None,
        }]);
        reg.insert(
            "p",
            Arc::new(Fake {
                seen: seen.clone(),
                saves,
                calls: calls.clone(),
                result,
            }),
        );
        let (ui_tx, rx) = broadcast::channel(32);
        let (imap_tx, mut imap_rx) = mpsc::channel(8);
        let appends = Arc::new(AtomicUsize::new(0));
        let a2 = appends.clone();
        tokio::spawn(async move {
            while let Some(cmd) = imap_rx.recv().await {
                if let ImapCommand::AppendSent { raw, ack, .. } = cmd {
                    assert!(!raw.is_empty());
                    a2.fetch_add(1, Ordering::SeqCst);
                    if let (Some(ack), Some(r)) = (ack, append.clone()) {
                        let _ = ack.send(r);
                    }
                }
            }
        });
        let payload = serde_json::to_string(&sample()).unwrap();
        let id = db
            .with_conn(|c| outbox::enqueue(c, "me@domain-a.com", &payload, 0))
            .unwrap();
        Harness {
            state: AppState {
                cfg: Arc::new(cfg),
                db,
                senders: Arc::new(reg),
                ui_tx,
                imap_tx,
            },
            calls,
            rx,
            id,
            appends,
            seen,
        }
    }

    fn row(h: &Harness) -> OutboxRow {
        h.state
            .db
            .with_conn(|c| outbox::get(c, &h.id))
            .unwrap()
            .unwrap()
    }

    fn events(h: &mut Harness) -> Vec<OutboxStatus> {
        let mut v = vec![];
        while let Ok(UiEvent::OutboxStatus { status, .. }) = h.rx.try_recv() {
            v.push(status);
        }
        v
    }

    const T: Duration = Duration::from_millis(300);

    #[tokio::test]
    async fn success_marks_sent() {
        let mut h = harness(ok, Some(Ok(())));
        assert_eq!(tick(&h.state, 10, T).await.unwrap(), 1);
        assert_eq!(row(&h).status, OutboxStatus::Sent);
        assert_eq!(h.calls.load(Ordering::SeqCst), 1);
        assert_eq!(h.appends.load(Ordering::SeqCst), 1);
        assert_eq!(events(&mut h), [OutboxStatus::Sending, OutboxStatus::Sent]);
    }

    #[tokio::test]
    async fn stored_files_reach_the_provider_and_go_when_sent() {
        let h = harness(ok, Some(Ok(())));
        h.state
            .db
            .with_conn(|c| {
                let up = outbox_attachments::insert_pending(c, "a.bin", "x/y", b"AAA", 1)?;
                outbox_attachments::attach(c, &h.id, &[up.id])
            })
            .unwrap();
        tick(&h.state, 10, T).await.unwrap();
        assert_eq!(row(&h).status, OutboxStatus::Sent);
        assert_eq!(*h.seen.lock().unwrap(), [1], "the provider got the file");
        let left = h
            .state
            .db
            .with_conn(|c| outbox_attachments::load(c, &h.id))
            .unwrap();
        assert!(left.is_empty(), "deleted once sent");
    }

    #[tokio::test]
    async fn gmail_smtp_skips_append_and_goes_final() {
        let mut h = harness_with(ok, Some(Ok(())), true);
        assert_eq!(tick(&h.state, 10, T).await.unwrap(), 1);
        let r = row(&h);
        assert_eq!((r.status, r.last_error), (OutboxStatus::Sent, None));
        assert_eq!(h.calls.load(Ordering::SeqCst), 1);
        assert_eq!(h.appends.load(Ordering::SeqCst), 0);
        assert_eq!(events(&mut h), [OutboxStatus::Sending, OutboxStatus::Sent]);
        assert_eq!(tick(&h.state, 1_000_000, T).await.unwrap(), 0);
        assert_eq!(h.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn append_failure_then_append_only_retry() {
        let h = harness(ok, Some(Err("boom".into())));
        tick(&h.state, 10, T).await.unwrap();
        let r = row(&h);
        assert_eq!(r.status, OutboxStatus::SentUnarchived);
        assert_eq!(r.last_error.as_deref(), Some("boom"));
        // Not re-sent on later ticks.
        assert_eq!(tick(&h.state, 1_000_000, T).await.unwrap(), 0);
        assert_eq!(h.calls.load(Ordering::SeqCst), 1);
        // Failing retry keeps the state; APPEND attempted again, provider untouched.
        assert_eq!(retry_unarchived(&h.state, i64::MAX, T).await.unwrap(), 0);
        assert_eq!(h.appends.load(Ordering::SeqCst), 2);
        assert_eq!(row(&h).status, OutboxStatus::SentUnarchived);
        assert_eq!(h.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn append_retry_success_marks_sent() {
        let h = harness(ok, Some(Ok(())));
        h.state
            .db
            .with_conn(|c| {
                outbox::claim_due(c, 10, 1)?;
                outbox::mark_sent_unarchived(c, &h.id, "earlier")
            })
            .unwrap();
        assert_eq!(retry_unarchived(&h.state, i64::MAX, T).await.unwrap(), 1);
        assert_eq!(row(&h).status, OutboxStatus::Sent);
        assert_eq!(h.calls.load(Ordering::SeqCst), 0);
    }

    /// Fake IMAP task that acks every APPEND with `Ok`; returns its APPEND counter.
    fn imap_ok(h: &mut Harness) -> Arc<AtomicUsize> {
        let (tx, mut rx) = mpsc::channel(8);
        h.state.imap_tx = tx;
        let n = Arc::new(AtomicUsize::new(0));
        let n2 = n.clone();
        tokio::spawn(async move {
            while let Some(cmd) = rx.recv().await {
                if let ImapCommand::AppendSent { ack: Some(ack), .. } = cmd {
                    n2.fetch_add(1, Ordering::SeqCst);
                    let _ = ack.send(Ok(()));
                }
            }
        });
        n
    }

    #[tokio::test]
    async fn append_backs_off_gives_up_and_refile_files_it_without_resending() {
        let mut h = harness(ok, Some(Err("NO [TRYCREATE]".into())));
        let mut now = 10;
        tick(&h.state, now, T).await.unwrap();
        let r = row(&h);
        assert_eq!(r.status, OutboxStatus::SentUnarchived);
        let tries = |h: &Harness| {
            h.state
                .db
                .with_conn(|c| {
                    Ok(c.query_row(
                        "SELECT append_tries, append_next_at FROM outbox WHERE id = ?1",
                        [&h.id],
                        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
                    )?)
                })
                .unwrap()
        };
        assert_eq!(tries(&h), (1, now + 30), "first APPEND failure counts");
        // Not due before the backoff ends.
        retry_unarchived(&h.state, now + 29, T).await.unwrap();
        assert_eq!(h.appends.load(Ordering::SeqCst), 1);
        for n in 2..=outbox::MAX_APPEND_TRIES {
            now = tries(&h).1;
            assert_eq!(retry_unarchived(&h.state, now, T).await.unwrap(), 0);
            assert_eq!(tries(&h), (n, now + outbox::append_backoff_secs(n)));
        }
        let appends = h.appends.load(Ordering::SeqCst);
        assert_eq!(appends as i64, outbox::MAX_APPEND_TRIES);
        retry_unarchived(&h.state, i64::MAX, T).await.unwrap();
        assert_eq!(h.appends.load(Ordering::SeqCst), appends, "gave up");
        let listed = h.state.db.with_conn(|c| outbox::list_not_filed(c)).unwrap();
        assert_eq!(listed.len(), 1);

        // Retry (refile): the next pass files it; the provider is never called again.
        let ok_appends = imap_ok(&mut h);
        assert!(h.state.db.with_conn(|c| outbox::refile(c, &h.id)).unwrap());
        assert_eq!(retry_unarchived(&h.state, now, T).await.unwrap(), 1);
        assert_eq!(ok_appends.load(Ordering::SeqCst), 1);
        assert_eq!(row(&h).status, OutboxStatus::Sent);
        assert_eq!(tick(&h.state, i64::MAX, T).await.unwrap(), 0);
        assert_eq!(h.calls.load(Ordering::SeqCst), 1, "sent once");
    }

    /// Two concurrent passes (worker + Retry button) APPEND a row once: single flight per row.
    #[tokio::test]
    async fn concurrent_retries_append_a_row_once() {
        let mut h = harness(ok, Some(Ok(())));
        h.state
            .db
            .with_conn(|c| {
                outbox::claim_due(c, 10, 1)?;
                outbox::mark_sent_unarchived(c, &h.id, "earlier")
            })
            .unwrap();
        // Slow fake IMAP: holds each APPEND 100 ms before the ack.
        let (tx, mut rx) = mpsc::channel(8);
        h.state.imap_tx = tx;
        let n = Arc::new(AtomicUsize::new(0));
        let n2 = n.clone();
        tokio::spawn(async move {
            while let Some(cmd) = rx.recv().await {
                if let ImapCommand::AppendSent { ack: Some(ack), .. } = cmd {
                    n2.fetch_add(1, Ordering::SeqCst);
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        let _ = ack.send(Ok(()));
                    });
                }
            }
        });
        let (a, b) = tokio::join!(
            retry_unarchived(&h.state, i64::MAX, T),
            retry_unarchived(&h.state, i64::MAX, T)
        );
        assert_eq!(a.unwrap() + b.unwrap(), 1);
        assert_eq!(n.load(Ordering::SeqCst), 1, "one APPEND");
        assert_eq!(row(&h).status, OutboxStatus::Sent);
        // The lock is released: a later pass may APPEND again (nothing due now).
        assert!(append_claim(&h.id).is_some());
    }

    /// fix WP-4 item 5: the APPEND is stored before it goes on the channel.
    #[tokio::test]
    async fn append_leaves_a_write_ahead_row() {
        let h = harness(ok, None);
        tick(&h.state, 10, T).await.unwrap();
        let jobs = h
            .state
            .db
            .with_conn(|c| crate::db::imap_jobs::list(c, 10))
            .unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].key, format!("append:{}", h.id));
        assert!(jobs[0].raw.as_ref().is_some_and(|r| !r.is_empty()));
    }

    #[tokio::test]
    async fn dropped_ack_is_unarchived() {
        let h = harness(ok, None);
        tick(&h.state, 10, T).await.unwrap();
        assert_eq!(row(&h).status, OutboxStatus::SentUnarchived);
    }

    #[tokio::test]
    async fn transient_requeues_with_backoff() {
        let mut h = harness(|| Err(SendError::Transient("503".into())), Some(Ok(())));
        tick(&h.state, 10, T).await.unwrap();
        let r = row(&h);
        assert_eq!(r.status, OutboxStatus::Queued);
        assert_eq!(r.attempts, 1);
        assert_eq!(r.send_at, 10 + outbox::backoff_secs(1));
        assert_eq!(h.appends.load(Ordering::SeqCst), 0);
        assert_eq!(tick(&h.state, 11, T).await.unwrap(), 0, "not due yet");
        assert_eq!(
            events(&mut h),
            [OutboxStatus::Sending, OutboxStatus::Queued]
        );
    }

    #[tokio::test]
    async fn permanent_and_config_fail() {
        for f in [
            (|| Err(SendError::Permanent("422".into()))) as fn() -> _,
            || Err(SendError::Config("no provider".into())),
        ] {
            let mut h = harness(f, Some(Ok(())));
            tick(&h.state, 10, T).await.unwrap();
            let r = row(&h);
            assert_eq!(r.status, OutboxStatus::Failed);
            assert!(r.last_error.is_some());
            assert_eq!(
                events(&mut h),
                [OutboxStatus::Sending, OutboxStatus::Failed]
            );
        }
    }

    #[tokio::test]
    async fn provider_success_persisted_before_append() {
        let mut h = harness(ok, Some(Ok(())));
        let (tx, mut rx) = mpsc::channel(1);
        h.state.imap_tx = tx;
        let state = h.state.clone();
        let t = tokio::spawn(async move { tick(&state, 10, Duration::from_secs(5)).await });
        let Some(ImapCommand::AppendSent {
            ack, message_id, ..
        }) = rx.recv().await
        else {
            panic!("expected AppendSent");
        };
        assert_eq!(message_id, "<abc@domain-a.com>");
        // While the APPEND is in flight the provider success is already durable:
        // a crash now must not lead to a re-send.
        assert_eq!(row(&h).status, OutboxStatus::SentUnarchived);
        h.state
            .db
            .with_conn(|c| outbox::recover_stale_sending(c))
            .unwrap();
        assert_eq!(row(&h).status, OutboxStatus::SentUnarchived);
        ack.unwrap().send(Ok(())).unwrap();
        t.await.unwrap().unwrap();
        let r = row(&h);
        assert_eq!((r.status, r.last_error), (OutboxStatus::Sent, None));
        assert_eq!(events(&mut h), [OutboxStatus::Sending, OutboxStatus::Sent]);
    }

    #[tokio::test]
    async fn full_imap_channel_times_out() {
        let mut h = harness(ok, Some(Ok(())));
        let (tx, _rx) = mpsc::channel(1);
        tx.try_send(ImapCommand::SetFlags {
            uids: vec![1],
            add: vec![],
            remove: vec![],
        })
        .unwrap();
        h.state.imap_tx = tx;
        tokio::time::timeout(Duration::from_secs(5), tick(&h.state, 10, T))
            .await
            .expect("tick must not block on a full IMAP channel")
            .unwrap();
        assert_eq!(row(&h).status, OutboxStatus::SentUnarchived);
    }

    #[tokio::test]
    async fn bad_payload_fails() {
        let h = harness(ok, Some(Ok(())));
        h.state
            .db
            .with_conn(|c| {
                c.execute("UPDATE outbox SET payload_json = 'nope'", [])?;
                Ok(())
            })
            .unwrap();
        tick(&h.state, 10, T).await.unwrap();
        assert_eq!(row(&h).status, OutboxStatus::Failed);
        assert_eq!(h.calls.load(Ordering::SeqCst), 0);
    }
    /// A reply with a project labels its thread at provider success (Gmail SMTP path).
    #[tokio::test]
    async fn reply_with_a_project_labels_its_thread_when_sent() {
        use crate::db::projects;
        use crate::db::threads::{Container, NewMessage, upsert_message};
        let mut h = harness_with(ok, Some(Ok(())), true);
        let mut email = sample();
        email.in_reply_to = Some("<parent@x>".into());
        let (payload, id) = (serde_json::to_string(&email).unwrap(), h.id.clone());
        h.state
            .db
            .with_conn(|c| {
                c.execute(
                    "UPDATE outbox SET payload_json = ?2 WHERE id = ?1",
                    rusqlite::params![id, payload],
                )?;
                upsert_message(
                    c,
                    &NewMessage {
                        gm_msgid: 1,
                        gm_thrid: 77,
                        imap_uid: 1,
                        message_id_header: "<parent@x>".into(),
                        from_addr: "a@x.example".into(),
                        received_at: 10,
                        ..Default::default()
                    },
                    Container::Feed,
                )?;
                projects::create(c, "Acme", 1).unwrap();
                projects::add_pending(c, &email.message_id, &id, "Projects/Acme", 1)
            })
            .unwrap();
        tick(&h.state, 10, T).await.unwrap();
        assert_eq!(row(&h).status, OutboxStatus::Sent);
        let names = h
            .state
            .db
            .with_conn(|c| projects::thread_projects(c, 77))
            .unwrap();
        assert_eq!(names, vec!["Acme"]);
        let mut got = false;
        while let Ok(ev) = h.rx.try_recv() {
            got |= matches!(ev, UiEvent::ThreadUpdated { gm_thrid: 77 });
        }
        assert!(got, "ThreadUpdated sent");
    }
}
