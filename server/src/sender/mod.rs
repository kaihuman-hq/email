//! Outgoing mail: `EmailSender` trait, identity → provider routing, MIME builder,
//! outbox worker entry point. Provider impls live in submodules.

mod b64;
pub mod cloudflare;
pub mod gmail;
pub mod quote;
pub mod resend;
pub mod ses;
pub mod worker;

pub use worker::run_outbox_worker;

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::config::{Config, Identity, ProviderConfig, resolve_secret};

/// Spec §7.2. `message_id`, `in_reply_to`, `references` carry angle brackets
/// (`<uuid@domain>`), exactly as they appear in headers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutgoingEmail {
    pub from: String,
    pub from_name: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub text: String,
    pub html: Option<String>,
    pub message_id: String,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub filename: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendResult {
    pub provider_id: String,
    pub message_id: String,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum SendError {
    /// Network error, 429, 5xx: retry with backoff.
    #[error("transient send error: {0}")]
    Transient(String),
    /// Rejected by provider (4xx, invalid recipient…): do not retry.
    #[error("permanent send error: {0}")]
    Permanent(String),
    /// Missing provider/identity/secret.
    #[error("sender config error: {0}")]
    Config(String),
}

impl SendError {
    pub fn is_retryable(&self) -> bool {
        matches!(self, SendError::Transient(_))
    }
}

#[async_trait::async_trait]
pub trait EmailSender: Send + Sync {
    async fn send(&self, email: &OutgoingEmail) -> Result<SendResult, SendError>;

    /// True when the provider itself files the sent mail into the Gmail Sent folder
    /// (Gmail SMTP), so our IMAP APPEND would create a duplicate.
    fn saves_to_sent(&self) -> bool {
        false
    }
}

/// Maps identities (from addresses) to their provider's sender.
#[derive(Default)]
pub struct SenderRegistry {
    providers: HashMap<String, Arc<dyn EmailSender>>,
    identities: Vec<Identity>,
}

impl std::fmt::Debug for SenderRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SenderRegistry")
            .field("providers", &self.providers.keys().collect::<Vec<_>>())
            .field("identities", &self.identities)
            .finish()
    }
}

impl SenderRegistry {
    pub fn new(identities: Vec<Identity>) -> Self {
        Self {
            providers: HashMap::new(),
            identities,
        }
    }

    /// Build every configured provider. Providers whose secrets are missing are
    /// skipped with a warning so the app still boots (e.g. local UI work).
    pub fn from_config(cfg: &Config) -> Self {
        let mut reg = Self::new(cfg.identities.clone());
        for (name, p) in &cfg.providers {
            match build_provider(cfg, p) {
                Ok(s) => reg.insert(name.clone(), s),
                Err(e) => tracing::warn!(provider = %name, error = %e, "provider disabled"),
            }
        }
        reg
    }

    pub fn insert(&mut self, provider: impl Into<String>, sender: Arc<dyn EmailSender>) {
        self.providers.insert(provider.into(), sender);
    }

    pub fn identity(&self, from: &str) -> Option<&Identity> {
        self.identities
            .iter()
            .find(|i| i.email.eq_ignore_ascii_case(from.trim()))
    }

    /// Sender for the identity `from`.
    pub fn for_identity(&self, from: &str) -> Result<Arc<dyn EmailSender>, SendError> {
        let id = self
            .identity(from)
            .ok_or_else(|| SendError::Config(format!("no identity for {from}")))?;
        self.providers
            .get(&id.provider)
            .cloned()
            .ok_or_else(|| SendError::Config(format!("provider `{}` unavailable", id.provider)))
    }

    /// True when the sender for `from` already saves to Sent (skip the APPEND).
    pub fn saves_to_sent(&self, from: &str) -> bool {
        self.for_identity(from).is_ok_and(|s| s.saves_to_sent())
    }

    /// Route `email` by its `from` and send it.
    pub async fn send(&self, email: &OutgoingEmail) -> Result<SendResult, SendError> {
        self.for_identity(&email.from)?.send(email).await
    }
}

fn build_provider(cfg: &Config, p: &ProviderConfig) -> Result<Arc<dyn EmailSender>, SendError> {
    let secret = |env: &str| resolve_secret(env).map_err(|e| SendError::Config(e.to_string()));
    Ok(match p {
        ProviderConfig::Cloudflare {
            account_id,
            api_token_env,
        } => Arc::new(cloudflare::CloudflareSender::new(
            account_id.clone(),
            secret(api_token_env)?,
        )),
        ProviderConfig::Resend { api_key_env } => {
            Arc::new(resend::ResendSender::new(secret(api_key_env)?))
        }
        ProviderConfig::GmailSmtp { host, port } => Arc::new(gmail::GmailSender::new(
            host.clone(),
            *port,
            cfg.gmail.username.clone(),
            secret(&cfg.gmail.app_password_env)?,
        )),
        ProviderConfig::SesSmtp {
            host,
            port,
            username_env,
            password_env,
        } => Arc::new(ses::SesSender::new(
            host.clone(),
            *port,
            secret(username_env)?,
            secret(password_env)?,
        )),
    })
}

/// New `<uuid@domain>` Message-ID for an address `user@domain`.
pub fn generate_message_id(from: &str) -> String {
    let domain = from.rsplit_once('@').map_or("localhost", |(_, d)| d);
    format!("<{}@{}>", uuid::Uuid::new_v4(), domain)
}

fn strip_angle(id: &str) -> &str {
    id.trim().trim_start_matches('<').trim_end_matches('>')
}

/// Canonical RFC 5322 bytes (for SES SMTP and IMAP APPEND). Bcc is omitted.
pub fn build_mime(email: &OutgoingEmail) -> Vec<u8> {
    use mail_builder::MessageBuilder;
    use mail_builder::headers::address::Address;

    fn addrs(v: &[String]) -> Address<'_> {
        Address::new_list(v.iter().map(|a| Address::from(a.as_str())).collect())
    }
    let mut b = MessageBuilder::new()
        .from((email.from_name.as_str(), email.from.as_str()))
        .subject(email.subject.as_str())
        .message_id(strip_angle(&email.message_id))
        .date(crate::db::now_unix())
        .text_body(email.text.as_str());
    if !email.to.is_empty() {
        b = b.to(addrs(&email.to));
    }
    if !email.cc.is_empty() {
        b = b.cc(addrs(&email.cc));
    }
    if let Some(irt) = &email.in_reply_to {
        b = b.in_reply_to(strip_angle(irt));
    }
    if !email.references.is_empty() {
        b = b.references(
            email
                .references
                .iter()
                .map(|r| strip_angle(r))
                .collect::<Vec<_>>(),
        );
    }
    if let Some(html) = &email.html {
        b = b.html_body(html.as_str());
    }
    for a in &email.attachments {
        b = b.attachment(
            a.content_type.as_str(),
            a.filename.as_str(),
            a.data.as_slice(),
        );
    }
    b.write_to_vec().unwrap_or_else(|e| {
        tracing::error!(error = %e, message_id = %email.message_id, "build_mime failed");
        Vec::new()
    })
}

/// Render the Markdown composer body to (text, html).
pub fn render_markdown(md: &str) -> (String, String) {
    let parser = pulldown_cmark::Parser::new(md);
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, parser);
    (md.to_string(), html)
}

pub(crate) fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .unwrap_or_default()
}

/// HTTP status -> error class: 429/5xx (and 408) transient, other non-2xx permanent.
pub(crate) fn classify_status(status: u16, body: &str) -> SendError {
    let snippet: String = body.chars().take(500).collect();
    let msg = format!("http {status}: {snippet}");
    if status == 429 || status == 408 || status >= 500 {
        SendError::Transient(msg)
    } else {
        SendError::Permanent(msg)
    }
}

/// Network-level failure (connect, timeout, body read): always retryable.
pub(crate) fn classify_failure(e: reqwest::Error) -> SendError {
    SendError::Transient(format!("network: {e}"))
}

#[cfg(test)]
pub(crate) mod testutil {
    use super::*;
    use std::sync::{Arc, Mutex};

    pub fn sample() -> OutgoingEmail {
        OutgoingEmail {
            from: "me@domain-a.com".into(),
            from_name: "Me".into(),
            to: vec!["you@x.com".into()],
            subject: "Re: Hi".into(),
            text: "hello".into(),
            message_id: "<abc@domain-a.com>".into(),
            in_reply_to: Some("<parent@x.com>".into()),
            references: vec!["<root@x.com>".into(), "<parent@x.com>".into()],
            ..Default::default()
        }
    }

    /// (path, Authorization header) of each request received.
    pub type Hits = Arc<Mutex<Vec<(String, Option<String>)>>>;

    /// Local HTTP server answering every POST with `status`/`body`. Returns its origin.
    pub async fn mock_server(status: u16, body: &'static str) -> (String, Hits) {
        use axum::http::{HeaderMap, StatusCode, Uri};
        let hits: Hits = Hits::default();
        let h = hits.clone();
        let app = axum::Router::new().fallback(move |uri: Uri, headers: HeaderMap| {
            let h = h.clone();
            async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .map(String::from);
                h.lock().unwrap().push((uri.path().to_string(), auth));
                (StatusCode::from_u16(status).unwrap(), body)
            }
        });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (format!("http://{addr}"), hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn email() -> OutgoingEmail {
        OutgoingEmail {
            from: "me@domain-a.com".into(),
            from_name: "Me".into(),
            to: vec!["you@x.com".into()],
            subject: "Re: Hi".into(),
            text: "hello".into(),
            message_id: "<abc@domain-a.com>".into(),
            in_reply_to: Some("<parent@x.com>".into()),
            references: vec!["<root@x.com>".into(), "<parent@x.com>".into()],
            ..Default::default()
        }
    }

    #[test]
    fn mime_has_threading_headers() {
        let raw = String::from_utf8(build_mime(&email())).unwrap();
        assert!(raw.contains("Message-ID: <abc@domain-a.com>"), "{raw}");
        assert!(raw.contains("In-Reply-To: <parent@x.com>"), "{raw}");
        assert!(raw.contains("<root@x.com> <parent@x.com>"), "{raw}");
        assert!(raw.contains("Subject: Re: Hi"));
    }

    struct Ok200;
    #[async_trait::async_trait]
    impl EmailSender for Ok200 {
        async fn send(&self, e: &OutgoingEmail) -> Result<SendResult, SendError> {
            Ok(SendResult {
                provider_id: "p1".into(),
                message_id: e.message_id.clone(),
            })
        }
    }

    #[tokio::test]
    async fn registry_routes_by_identity() {
        let mut reg = SenderRegistry::new(vec![Identity {
            email: "me@domain-a.com".into(),
            name: "Me".into(),
            provider: "cf".into(),
            default: true,
        }]);
        assert!(matches!(
            reg.send(&email()).await,
            Err(SendError::Config(_))
        ));
        reg.insert("cf", Arc::new(Ok200));
        assert_eq!(reg.send(&email()).await.unwrap().provider_id, "p1");
        let mut other = email();
        other.from = "nobody@else.com".into();
        assert!(reg.send(&other).await.is_err());
    }

    #[test]
    fn mime_alternative_attachments_and_no_bcc() {
        let mut e = email();
        e.html = Some("<p>hello</p>".into());
        e.bcc = vec!["secret@x.com".into()];
        e.cc = vec!["cc@x.com".into()];
        e.attachments = vec![Attachment {
            filename: "a.txt".into(),
            content_type: "text/plain".into(),
            data: b"attached".to_vec(),
        }];
        let raw = String::from_utf8(build_mime(&e)).unwrap();
        assert!(raw.contains("multipart/mixed"), "{raw}");
        assert!(raw.contains("multipart/alternative"), "{raw}");
        assert!(raw.contains("text/html") && raw.contains("text/plain"));
        assert!(raw.contains("a.txt"));
        assert!(raw.contains("Cc: cc@x.com") || raw.contains("cc@x.com"));
        assert!(!raw.to_lowercase().contains("bcc"), "{raw}");
        assert!(!raw.contains("secret@x.com"), "{raw}");
    }

    #[test]
    fn message_id_and_markdown() {
        let id = generate_message_id("me@domain-a.com");
        assert!(id.starts_with('<') && id.ends_with("@domain-a.com>"));
        let (_, html) = render_markdown("**hi**");
        assert!(html.contains("<strong>hi</strong>"));
    }
}
