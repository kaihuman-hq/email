//! What the MCP router needs from the application state, as `FromRef` parts, so `mcp` / `ops`
//! stay free of the web layer's types.

use std::sync::Arc;

use axum::extract::FromRef;

use crate::config::Config;
use crate::db::Db;
use crate::web::AppState;

impl FromRef<AppState> for Db {
    fn from_ref(s: &AppState) -> Db {
        s.db.clone()
    }
}

impl FromRef<AppState> for Arc<Config> {
    fn from_ref(s: &AppState) -> Arc<Config> {
        s.cfg.clone()
    }
}

impl FromRef<AppState> for tokio::sync::mpsc::Sender<crate::imap::ImapCommand> {
    fn from_ref(s: &AppState) -> Self {
        s.imap_tx.clone()
    }
}
