//! Binary entry: config → SQLite → AppState → tasks (IMAP sync, outbox, optional AI, web).

use std::sync::Arc;

use anyhow::Context;
use email_server::config::Config;
use email_server::db::{Db, outbox};
use email_server::imap;
use email_server::sender::{self, SenderRegistry};
use email_server::web::{self, AppState};
use tokio::sync::{broadcast, mpsc};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cfg = Arc::new(Config::load().context("loading config")?);
    let db = Db::open(&cfg.server.db_path)
        .with_context(|| format!("opening db {}", cfg.server.db_path.display()))?;
    let me: Vec<String> = cfg
        .identities
        .iter()
        .map(|i| i.email.clone())
        .chain([cfg.gmail.username.clone()])
        .collect();
    let me_notice = me.clone();
    db.call(move |c| email_server::db::stats::rebuild(c, &me))
        .await?;
    // Zero plan F3: notice kinds of mail stored before migration 043, in small batches.
    {
        let db = db.clone();
        tokio::spawn(async move {
            let me = Arc::new(me_notice);
            loop {
                let me = me.clone();
                match db
                    .call(move |c| email_server::db::notice::backfill(c, &me, 200))
                    .await
                {
                    Ok(false) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
                    Ok(true) => break,
                    Err(e) => {
                        tracing::warn!(error = %e, "notice kind backfill stopped");
                        break;
                    }
                }
            }
        });
    }
    // fix2 search: words of mail stored before migration 032, in small batches.
    {
        let db = db.clone();
        tokio::spawn(async move {
            loop {
                match db
                    .call(|c| email_server::db::vocab_words::backfill(c, 200))
                    .await
                {
                    // Short batches with a pause: requests share the one connection.
                    Ok(false) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
                    Ok(true) => break,
                    Err(e) => {
                        tracing::warn!(error = %e, "vocab words backfill stopped");
                        break;
                    }
                }
            }
        });
    }
    db.call(|c| email_server::db::projects::prune_pending(c, email_server::db::now_unix()))
        .await?;
    let recovered = db.call(|c| outbox::recover_stale_sending(c)).await?;
    if recovered > 0 {
        tracing::warn!(recovered, "requeued outbox rows left in `sending`");
    }

    let (ui_tx, _) = broadcast::channel(256);
    let (imap_tx, imap_rx) = mpsc::channel(64);
    let state = AppState {
        senders: Arc::new(SenderRegistry::from_config(&cfg)),
        cfg: Arc::clone(&cfg),
        db,
        ui_tx,
        imap_tx,
    };

    let imap_task = tokio::spawn(imap::run_sync(state.clone(), imap_rx));
    let outbox_task = tokio::spawn(sender::run_outbox_worker(state.clone()));
    let timers_task = tokio::spawn(email_server::workflow::timers::run_worker(state.clone()));
    let ai_task = tokio::spawn(email_server::triage::ai::run_worker(state.clone()));
    let push_task = tokio::spawn(email_server::push::run_dispatcher(state.clone()));
    let trash_task = tokio::spawn(email_server::trash::run_sweeper(state.clone()));

    let listener = tokio::net::TcpListener::bind(&cfg.server.bind)
        .await
        .with_context(|| format!("binding {}", cfg.server.bind))?;
    tracing::info!(addr = %cfg.server.bind, "listening");
    web::serve(state, listener, shutdown_signal()).await?;

    imap_task.abort();
    outbox_task.abort();
    ai_task.abort();
    timers_task.abort();
    trash_task.abort();
    push_task.abort();
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("shutting down");
}
