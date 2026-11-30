//! async-imap TLS session with X-GM-* fetch/store and APPEND.
//! Stub — implemented by the IMAP session.

use crate::config::GmailConfig;

/// Connection parameters for the Gmail IMAP session.
#[derive(Debug, Clone)]
pub struct ImapClient {
    pub host: String,
    pub port: u16,
    pub username: String,
}

impl ImapClient {
    pub fn new(cfg: &GmailConfig) -> Self {
        Self {
            host: cfg.imap_host.clone(),
            port: cfg.imap_port,
            username: cfg.username.clone(),
        }
    }
}
