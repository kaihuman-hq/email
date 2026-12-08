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

/// A usable Message-ID: non-empty, no whitespace or control characters, and angle brackets
/// only as one surrounding pair (anything else could inject header content).
pub fn valid_message_id(id: &str) -> bool {
    let inner = id
        .strip_prefix('<')
        .and_then(|r| r.strip_suffix('>'))
        .unwrap_or(id);
    !inner.is_empty()
        && !id.chars().any(|c| c.is_whitespace() || c.is_control())
        && !inner.contains(['<', '>'])
}

/// `In-Reply-To` and `References` for a reply to `parent_id` whose own `References` header
/// is `parent_refs`; invalid ids are dropped.
pub fn reply_headers(parent_id: &str, parent_refs: Option<&str>) -> (Option<String>, Vec<String>) {
    let mut refs: Vec<String> = parent_refs
        .unwrap_or_default()
        .split_whitespace()
        .filter(|r| valid_message_id(r))
        .map(str::to_string)
        .collect();
    if !valid_message_id(parent_id) {
        return (None, refs);
    }
    refs.push(parent_id.to_string());
    (Some(parent_id.to_string()), refs)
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
    if let Some(irt) = email.in_reply_to.as_deref().filter(|i| valid_message_id(i)) {
        b = b.in_reply_to(strip_angle(irt));
    }
    let refs: Vec<&str> = email
        .references
        .iter()
        .filter(|r| valid_message_id(r))
        .map(|r| strip_angle(r))
        .collect();
    if !refs.is_empty() {
        b = b.references(refs);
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

/// Byte range `(start, end)` of the signature block in a composer body: it starts at a line
/// that is exactly `-- ` (the standard delimiter) and runs to the quoted original (a line
/// starting with `>` or `On … wrote:`) or the end. `start` is the delimiter line's start.
pub fn signature_span(body: &str) -> Option<(usize, usize)> {
    let mut pos = 0;
    let mut start = None;
    for line in body.split_inclusive('\n') {
        let l = line.trim_end_matches(['\n', '\r']);
        if start.is_none() {
            if l == "-- " {
                start = Some(pos);
            }
        } else if l.starts_with('>') || (l.starts_with("On ") && l.ends_with("wrote:")) {
            return start.map(|s| (s, pos));
        }
        pos += line.len();
    }
    start.map(|s| (s, body.len()))
}

fn md_html(md: &str) -> String {
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, pulldown_cmark::Parser::new(md));
    html
}

/// Render the Markdown composer body to (text, html). The signature block (see
/// [`signature_span`]) becomes `<div class="signature">-- <br>…</div>` in the HTML part; the
/// text part keeps the body as typed, so it carries the `-- ` delimiter and the signature.
pub fn render_markdown(md: &str) -> (String, String) {
    let html = match signature_span(md) {
        Some((a, b)) => {
            let sig = md[a..b].split_once('\n').map_or("", |(_, r)| r).trim_end();
            let sig_html = md_html(sig);
            let sig_html = sig_html.trim_end().replace("</p>\n<p>", "<br><br>");
            let sig_html = sig_html
                .strip_prefix("<p>")
                .and_then(|h| h.strip_suffix("</p>"))
                .unwrap_or(&sig_html)
                .replace('\n', "<br>\n");
            format!(
                "{}<div class=\"signature\">-- <br>\n{}</div>\n{}",
                md_html(&md[..a]),
                sig_html,
                md_html(&md[b..])
            )
        }
        None => md_html(md),
    };
    (md.to_string(), MD_CLEANER.clean(&html).to_string())
}

/// Allowlist for rendered Markdown (sec C1): text formatting, `http(s)` / `mailto` links, lists,
/// paragraphs, quotes and code; no images, no `style`, no event handlers. `div.signature` is kept
/// for the signature block.
static MD_CLEANER: std::sync::LazyLock<ammonia::Builder<'static>> =
    std::sync::LazyLock::new(|| {
        let mut b = ammonia::Builder::empty();
        b.tags(
            [
                "a",
                "b",
                "strong",
                "i",
                "em",
                "u",
                "s",
                "del",
                "strike",
                "sub",
                "sup",
                "small",
                "mark",
                "code",
                "pre",
                "p",
                "br",
                "hr",
                "blockquote",
                "ul",
                "ol",
                "li",
                "h1",
                "h2",
                "h3",
                "h4",
                "h5",
                "h6",
                "div",
            ]
            .into(),
        )
        .add_tag_attributes("a", ["href"])
        .add_tag_attributes("ol", ["start"])
        .add_allowed_classes("div", ["signature"])
        .url_schemes(["http", "https", "mailto"].into())
        .url_relative(ammonia::UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"));
        b
    });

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

    #[test]
    fn signature_in_text_and_html_parts() {
        let body = "Hi there\n\n-- \n**Me**\nCEO, Acme\n\n> quoted\n";
        let (text, html) = render_markdown(body);
        assert!(text.contains("\n-- \n**Me**"), "{text}");
        assert!(html.contains("<p>Hi there</p>"), "{html}");
        assert!(
            html.contains(
                "<div class=\"signature\">-- <br>\n<strong>Me</strong><br>\nCEO, Acme</div>"
            ),
            "{html}"
        );
        assert!(
            html.find("signature").unwrap() < html.find("quoted").unwrap(),
            "{html}"
        );
        let mut e = email();
        (e.text, e.html) = (text, Some(html));
        let mime = String::from_utf8(build_mime(&e)).unwrap();
        assert!(
            mime.contains("--=20\r\n**Me**") || mime.contains("--=20\n**Me**"),
            "{mime}"
        );
        assert!(mime.contains("<div class=\"signature\">"), "{mime}");
    }

    #[test]
    fn signature_span_cases() {
        assert_eq!(signature_span("a\nb"), None);
        assert_eq!(signature_span("a\n-- x\nb"), None);
        assert_eq!(signature_span("a\n-- \ns"), Some((2, 7)));
        let b = "a\n-- \ns\nOn Mon, X wrote:\n> q";
        let (s, e) = signature_span(b).unwrap();
        assert_eq!(&b[s..e], "-- \ns\n");
        assert_eq!(signature_span("-- \ns"), Some((0, 5)));
    }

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
    fn message_ids_are_checked() {
        assert!(valid_message_id("<a@b.c>"));
        assert!(!valid_message_id("<a@b.c> <d@e>"));
        assert!(!valid_message_id("<a@b.c>\r\nBcc: x@y.z"));
        assert!(!valid_message_id("<>"));
        assert!(!valid_message_id("<a<b>"));
        let (irt, refs) = reply_headers("<p@x>", Some("<r@x> bad\u{1}id <q@x>"));
        assert_eq!(irt.as_deref(), Some("<p@x>"));
        assert_eq!(refs, ["<r@x>", "<q@x>", "<p@x>"]);
        assert_eq!(reply_headers("<p@x> <y@x>", None), (None, vec![]));
        let mut e = email();
        e.in_reply_to = Some("<p@x>\r\nBcc: evil@x.example".into());
        e.references = vec!["<r@x>\r\nX: y".into()];
        let raw = String::from_utf8(build_mime(&e)).unwrap();
        assert!(!raw.contains("evil@x.example"), "{raw}");
        assert!(!raw.contains("In-Reply-To"), "{raw}");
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
            signature: None,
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
        // Header lines only: a random MIME boundary can contain "bcc".
        assert!(
            !raw.lines().any(|l| l.to_lowercase().starts_with("bcc:")),
            "{raw}"
        );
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
