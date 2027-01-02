//! `config.toml` loading and `*_env` secret resolution.
//!
//! Source order: env `EMAIL_CONFIG_TOML` (full TOML text, used on Fly), else the
//! file at env `EMAIL_CONFIG` (default `./config.toml`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

pub const ENV_CONFIG_PATH: &str = "EMAIL_CONFIG";
pub const ENV_CONFIG_TOML: &str = "EMAIL_CONFIG_TOML";
pub const ENV_DB_PATH: &str = "EMAIL_DB_PATH";
pub const ENV_BIND: &str = "EMAIL_BIND";
pub const DEFAULT_CONFIG_PATH: &str = "./config.toml";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("reading config file {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("parsing config: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("invalid config: {0}")]
    Invalid(String),
    #[error("secret env var `{0}` is not set or empty")]
    MissingSecret(String),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub server: ServerConfig,
    pub gmail: GmailConfig,
    #[serde(default)]
    pub providers: BTreeMap<String, ProviderConfig>,
    #[serde(default)]
    pub identities: Vec<Identity>,
    #[serde(default)]
    pub ai: AiConfig,
    #[serde(default)]
    pub kaihuman: KaihumanConfig,
    /// `[github]`: export conversations into a repository.
    #[serde(default)]
    pub github: GithubConfig,
    /// Grouping ("stacks") rules, tried before the built-in defaults.
    #[serde(default)]
    pub groups: Vec<GroupRule>,
    #[serde(default)]
    pub workflow: WorkflowConfig,
    /// `[dev]`: the Dev view and its Gmail label.
    #[serde(default)]
    pub dev: DevConfig,
    /// Compiled grouping / needs-action regexes (built by `validate`).
    #[serde(default)]
    pub calendar: CalendarConfig,
    /// `[push]`: Web Push for desktop notifications.
    #[serde(default)]
    pub push: PushConfig,
    /// `[agent]`: OAuth + MCP access for agents (off by default; needs the proxy secret).
    #[serde(default)]
    pub agent: AgentConfig,
    #[serde(skip)]
    engine: std::sync::OnceLock<std::sync::Arc<crate::workflow::Engine>>,
}

/// One `[[groups]]` rule: every given matcher (case-insensitive regex) must match;
/// named captures (`(?P<repo>…)`) and `{domain}` / `{from}` fill `key` / `title`.
#[derive(Debug, Clone, Default, Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GroupRule {
    /// Group kind shown to the UI (`github`, `npm`, `crates`, `bulk`, or any name).
    pub kind: String,
    /// Regex on the sender address.
    #[serde(default)]
    pub from: Option<String>,
    /// Regex on the `List-Id` header (must be present).
    #[serde(default)]
    pub list_id: Option<String>,
    /// Regex on the subject.
    #[serde(default)]
    pub subject: Option<String>,
    /// Header name that must be present (`header_regex` narrows its value).
    #[serde(default)]
    pub header: Option<String>,
    #[serde(default)]
    pub header_regex: Option<String>,
    /// Group key template, e.g. `github:{owner}/{repo}` (stored lowercase).
    pub key: String,
    /// Display title template; defaults to the key.
    #[serde(default)]
    pub title: Option<String>,
    /// Threads of this rule's `kind` belong to the Dev view.
    #[serde(default)]
    pub dev: bool,
}

/// `[dev]`: the Dev view (developer notifications collected in one place).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DevConfig {
    /// Detect dev mail, show the Dev view and mirror the label to Gmail.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Gmail user label put on dev threads.
    #[serde(default = "default_dev_label")]
    pub label: String,
    /// Extra sender patterns: `*@ci.example.com`, `user@x.com` or a bare domain
    /// (`example.org` also matches its subdomains).
    #[serde(default)]
    pub extra_senders: Vec<String>,
}

impl Default for DevConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            label: default_dev_label(),
            extra_senders: Vec::new(),
        }
    }
}

fn default_dev_label() -> String {
    "Dev".into()
}

/// `[workflow]`: grouping switches, needs-action triggers, spam fetch size.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowConfig {
    /// Append the built-in github / npm / crates.io group rules.
    #[serde(default = "default_true")]
    pub builtin_groups: bool,
    /// Group remaining bulk mail (List-Id / List-Unsubscribe / Precedence) per sender domain.
    #[serde(default = "default_true")]
    pub group_bulk_by_domain: bool,
    /// `X-GitHub-Reason` values that set `needs_action`.
    #[serde(default = "default_needs_action_reasons")]
    pub needs_action_reasons: Vec<String>,
    /// Case-insensitive regexes on GitHub mail bodies that set `needs_action`.
    #[serde(default = "default_needs_action_body")]
    pub needs_action_body: Vec<String>,
    /// Newest spam messages fetched by `POST /spam/refresh`.
    #[serde(default = "default_spam_limit")]
    pub spam_limit: usize,
    /// Seconds a deleted thread stays undoable before it is moved to Gmail's Trash.
    #[serde(default = "default_trash_delay")]
    pub trash_delay_secs: u64,
}

impl Default for WorkflowConfig {
    fn default() -> Self {
        Self {
            builtin_groups: true,
            group_bulk_by_domain: true,
            needs_action_reasons: default_needs_action_reasons(),
            needs_action_body: default_needs_action_body(),
            spam_limit: default_spam_limit(),
            trash_delay_secs: default_trash_delay(),
        }
    }
}

fn default_true() -> bool {
    true
}
fn default_needs_action_reasons() -> Vec<String> {
    [
        "review_requested",
        "assign",
        "mention",
        "team_mention",
        "security_alert",
    ]
    .map(String::from)
    .to_vec()
}
fn default_needs_action_body() -> Vec<String> {
    [
        r"requested your review",
        r"review requested",
        r"requested changes",
    ]
    .map(String::from)
    .to_vec()
}
fn default_spam_limit() -> usize {
    100
}
fn default_trash_delay() -> u64 {
    10
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerConfig {
    #[serde(default = "default_bind")]
    pub bind: String,
    #[serde(default = "default_base_url")]
    pub base_url: String,
    #[serde(default = "default_db_path")]
    pub db_path: PathBuf,
    #[serde(default = "default_auth_token_env")]
    pub auth_token_env: String,
    /// Env var holding the shared secret the front proxy sends as `X-Proxy-Auth`.
    /// Unset or empty: no check.
    #[serde(default = "default_proxy_secret_env")]
    pub proxy_secret_env: String,
    /// Env var holding the break-glass enrol secret (D12): `/auth/enrol`, 15 min from
    /// process start, single use. Unset: enrolment closed.
    #[serde(default = "default_enrol_secret_env")]
    pub enrol_secret_env: String,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: default_bind(),
            base_url: default_base_url(),
            db_path: default_db_path(),
            auth_token_env: default_auth_token_env(),
            proxy_secret_env: default_proxy_secret_env(),
            enrol_secret_env: default_enrol_secret_env(),
        }
    }
}

fn default_bind() -> String {
    "127.0.0.1:8080".into()
}
fn default_base_url() -> String {
    "http://127.0.0.1:8080".into()
}
fn default_db_path() -> PathBuf {
    PathBuf::from("./data/mail.db")
}
fn default_auth_token_env() -> String {
    "APP_TOKEN".into()
}
fn default_proxy_secret_env() -> String {
    "PROXY_SECRET".into()
}
fn default_enrol_secret_env() -> String {
    "AUTH_ENROLL".into()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GmailConfig {
    #[serde(default = "default_imap_host")]
    pub imap_host: String,
    #[serde(default = "default_imap_port")]
    pub imap_port: u16,
    pub username: String,
    #[serde(default = "default_gmail_pw_env")]
    pub app_password_env: String,
    #[serde(default = "default_months_back")]
    pub sync_months_back: u32,
    /// The Gmail identity is the default From (default true); false keeps the
    /// explicit `default = true` identity (or the first one) as default.
    #[serde(default = "default_true")]
    pub default_identity: bool,
}

fn default_imap_host() -> String {
    "imap.gmail.com".into()
}
fn default_imap_port() -> u16 {
    993
}
fn default_gmail_pw_env() -> String {
    "GMAIL_APP_PASSWORD".into()
}
fn default_months_back() -> u32 {
    12
}

/// A sending provider, keyed by its name in `[providers.<name>]`.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProviderConfig {
    Cloudflare {
        account_id: String,
        api_token_env: String,
    },
    Resend {
        api_key_env: String,
    },
    /// Gmail SMTP (smtp.gmail.com:587 STARTTLS) with `gmail.username` and the
    /// Gmail app password (`gmail.app_password_env`). Gmail saves the mail to Sent.
    GmailSmtp {
        #[serde(default = "default_gmail_smtp_host")]
        host: String,
        #[serde(default = "default_smtp_port")]
        port: u16,
    },
    SesSmtp {
        host: String,
        #[serde(default = "default_smtp_port")]
        port: u16,
        username_env: String,
        password_env: String,
    },
}

impl ProviderConfig {
    /// Short human name of the sending service ("Gmail", "Resend", "Cloudflare", "SES").
    pub fn label(&self) -> &'static str {
        match self {
            Self::Cloudflare { .. } => "Cloudflare",
            Self::Resend { .. } => "Resend",
            Self::GmailSmtp { .. } => "Gmail",
            Self::SesSmtp { .. } => "SES",
        }
    }

    /// Largest total of attached files (raw bytes) the service takes: Gmail 25 MB,
    /// Cloudflare 25 MB, Resend 28 MB, SES 28 MB (both 40 MB after base64); MB = 2^20.
    pub fn max_attachment_bytes(&self) -> u64 {
        const MB: u64 = 1024 * 1024;
        match self {
            Self::Cloudflare { .. } | Self::GmailSmtp { .. } => 25 * MB,
            Self::Resend { .. } | Self::SesSmtp { .. } => 28 * MB,
        }
    }
}

fn default_gmail_smtp_host() -> String {
    "smtp.gmail.com".into()
}

/// Name of the implicit Gmail SMTP provider.
pub const GMAIL_PROVIDER: &str = "gmail";

fn default_smtp_port() -> u16 {
    587
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub email: String,
    #[serde(default)]
    pub name: String,
    /// Key into `providers`.
    pub provider: String,
    #[serde(default)]
    pub default: bool,
    /// Default signature (markdown) until one is saved on `/signatures`.
    #[serde(default)]
    pub signature: Option<String>,
}

/// Optional LLM features (spec §9 Phase 3). Active only when `enabled` and the
/// key in `api_key_env` resolves; every feature degrades to "off" otherwise.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiConfig {
    #[serde(default)]
    pub enabled: bool,
    /// `anthropic` (Messages API, default) or `openai_compatible` (chat completions).
    #[serde(default)]
    pub provider: String,
    /// API root; empty = provider default (`https://api.anthropic.com` /
    /// `https://api.openai.com/v1`).
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub api_key_env: String,
    /// Screener suggestions + extraction; empty = `claude-haiku-5-5`.
    #[serde(default)]
    pub triage_model: String,
    /// Reply drafts; empty = `claude-opus-5-5`.
    #[serde(default)]
    pub draft_model: String,
    /// Per-request timeout; 0 = 60 s.
    #[serde(default)]
    pub timeout_secs: u64,
    /// Model calls per UTC day (process-wide); 0 = 500.
    #[serde(default)]
    pub daily_budget: u32,
}

pub const DEFAULT_TRIAGE_MODEL: &str = "claude-haiku-5-5";
pub const DEFAULT_DRAFT_MODEL: &str = "claude-opus-5-5";

/// LLM wire protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiProvider {
    Anthropic,
    OpenAiCompatible,
}

impl AiConfig {
    pub fn provider_kind(&self) -> AiProvider {
        match self.provider.trim().to_ascii_lowercase().as_str() {
            "openai" | "openai_compatible" | "openai-compatible" => AiProvider::OpenAiCompatible,
            _ => AiProvider::Anthropic,
        }
    }

    pub fn base_url(&self) -> String {
        let b = self.base_url.trim().trim_end_matches('/');
        if !b.is_empty() {
            return b.to_string();
        }
        match self.provider_kind() {
            AiProvider::Anthropic => "https://api.anthropic.com".into(),
            AiProvider::OpenAiCompatible => "https://api.openai.com/v1".into(),
        }
    }

    pub fn triage_model(&self) -> &str {
        non_blank(&self.triage_model).unwrap_or(DEFAULT_TRIAGE_MODEL)
    }

    pub fn draft_model(&self) -> &str {
        non_blank(&self.draft_model).unwrap_or(DEFAULT_DRAFT_MODEL)
    }

    pub fn timeout(&self) -> std::time::Duration {
        std::time::Duration::from_secs(if self.timeout_secs == 0 {
            60
        } else {
            self.timeout_secs
        })
    }

    pub fn daily_budget(&self) -> u32 {
        if self.daily_budget == 0 {
            500
        } else {
            self.daily_budget
        }
    }

    /// API key when AI is enabled and configured; `None` = AI off.
    pub fn api_key(&self) -> Option<String> {
        if !self.enabled {
            return None;
        }
        resolve_secret(&self.api_key_env).ok()
    }
}

fn non_blank(s: &str) -> Option<&str> {
    Some(s.trim()).filter(|s| !s.is_empty())
}

/// Optional read-only Google Calendar agenda strip (spec §7.6 v2). Uses a
/// personal OAuth client's long-lived refresh token.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalendarConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_gcal_client_id_env")]
    pub client_id_env: String,
    #[serde(default = "default_gcal_client_secret_env")]
    pub client_secret_env: String,
    #[serde(default = "default_gcal_refresh_token_env")]
    pub refresh_token_env: String,
    #[serde(default = "default_calendar_id")]
    pub calendar_id: String,
    #[serde(default = "default_agenda_days")]
    pub days: u32,
    /// Overrides for tests / proxies.
    #[serde(default = "default_gcal_token_url")]
    pub token_url: String,
    #[serde(default = "default_gcal_api_base")]
    pub api_base: String,
    /// Env NAME holding the calendar's "Secret address in iCal format" (read-only HTTPS URL;
    /// the value is a bearer secret and never logged). Wins over the OAuth secrets when set.
    #[serde(default = "default_gcal_ical_url_env")]
    pub ical_url_env: String,
    /// Minutes added to UTC (`Z`) times of the iCal feed (no tz database: fixed, no DST).
    #[serde(default)]
    pub ical_offset_minutes: i32,
    /// `https://<origin>` of this app; the OAuth redirect URI is built from it (never from `Host`).
    #[serde(default)]
    pub public_origin: String,
    /// Env NAME holding the key that seals the stored refresh token (value never in config).
    #[serde(default = "default_cal_token_key_env")]
    pub token_key_env: String,
    /// Overrides for tests: Google's consent page and revoke endpoint.
    #[serde(default = "default_gcal_auth_url")]
    pub auth_url: String,
    #[serde(default = "default_gcal_revoke_url")]
    pub revoke_url: String,
}

impl Default for CalendarConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            client_id_env: default_gcal_client_id_env(),
            client_secret_env: default_gcal_client_secret_env(),
            refresh_token_env: default_gcal_refresh_token_env(),
            calendar_id: default_calendar_id(),
            days: default_agenda_days(),
            token_url: default_gcal_token_url(),
            api_base: default_gcal_api_base(),
            ical_url_env: default_gcal_ical_url_env(),
            ical_offset_minutes: 0,
            public_origin: String::new(),
            token_key_env: default_cal_token_key_env(),
            auth_url: default_gcal_auth_url(),
            revoke_url: default_gcal_revoke_url(),
        }
    }
}

fn default_gcal_ical_url_env() -> String {
    "GOOGLE_CALENDAR_ICAL_URL".into()
}
fn default_gcal_client_id_env() -> String {
    "GOOGLE_CLIENT_ID".into()
}
fn default_gcal_client_secret_env() -> String {
    "GOOGLE_CLIENT_SECRET".into()
}
fn default_gcal_refresh_token_env() -> String {
    "GOOGLE_REFRESH_TOKEN".into()
}
fn default_calendar_id() -> String {
    "primary".into()
}
fn default_agenda_days() -> u32 {
    7
}
fn default_gcal_token_url() -> String {
    "https://oauth2.googleapis.com/token".into()
}
fn default_cal_token_key_env() -> String {
    "CAL_TOKEN_KEY".into()
}
fn default_gcal_auth_url() -> String {
    "https://accounts.google.com/o/oauth2/v2/auth".into()
}
fn default_gcal_revoke_url() -> String {
    "https://oauth2.googleapis.com/revoke".into()
}
fn default_gcal_api_base() -> String {
    "https://www.googleapis.com/calendar/v3".into()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KaihumanConfig {
    /// kaihuman console; "Todo in kaihuman" (`p`) opens `{app_url}/quick-todo#text=..&url=..`.
    #[serde(default = "default_kaihuman_app_url")]
    pub app_url: String,
    /// Removed (the webhook promote is gone); still accepted so an old `config.toml` loads.
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub webhook_url: String,
    #[serde(default)]
    pub api_token_env: String,
    #[serde(default)]
    pub entity_url: String,
}

impl Default for KaihumanConfig {
    fn default() -> Self {
        Self {
            app_url: default_kaihuman_app_url(),
            enabled: false,
            webhook_url: String::new(),
            api_token_env: String::new(),
            entity_url: String::new(),
        }
    }
}

fn default_kaihuman_app_url() -> String {
    "https://app.kaihuman.com".into()
}

/// `[agent]`: agent access (`docs/plans/agent-api-plan.md`). Off by default. With it on the
/// server refuses to start without the proxy secret (`web::try_router`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentConfig {
    #[serde(default)]
    pub enabled: bool,
    /// Networks of grants with `net = anthropic` (CIDR strings). Empty: such grants are refused.
    #[serde(default)]
    pub anthropic_cidrs: Vec<String>,
}

/// `[push]`: payload-less Web Push (VAPID) so notifications arrive with the tab closed.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// VAPID `sub` claim; empty: `mailto:<gmail address>`.
    #[serde(default)]
    pub subject: String,
    /// Env var with the VAPID key (base64url PKCS#8 P-256). Empty: generated once, kept in the DB.
    #[serde(default)]
    pub vapid_key_env: String,
    /// Env var with the APNs auth key (`.p8`: PKCS#8 PEM or base64 DER). Empty: no APNs.
    #[serde(default)]
    pub apns_key_env: String,
    /// Key ID of that key (JWT `kid`).
    #[serde(default)]
    pub apns_key_id: String,
    /// Apple Developer Team ID (JWT `iss`).
    #[serde(default)]
    pub apns_team_id: String,
    /// App bundle id (`apns-topic`).
    #[serde(default = "default_apns_topic")]
    pub apns_topic: String,
}

fn default_apns_topic() -> String {
    "com.kaihuman.mail".to_string()
}

impl Default for PushConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            subject: String::new(),
            vapid_key_env: String::new(),
            apns_key_env: String::new(),
            apns_key_id: String::new(),
            apns_team_id: String::new(),
            apns_topic: default_apns_topic(),
        }
    }
}

/// `[github]`: export to a GitHub repository (docs/kaihuman-integration.md). The token
/// comes from the kaihuman sign-in (`login_url`, kept in server memory) or from the env
/// var named by `token_env`. Off when neither is available.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GithubConfig {
    /// Env var with a GitHub token (fine-grained PAT, Contents: read and write).
    #[serde(default = "default_github_token_env")]
    pub token_env: String,
    /// kaihuman auth-worker login URL (e.g. `https://auth.kaihuman.com/login?client=mail`).
    /// Empty: no sign-in button.
    #[serde(default)]
    pub login_url: String,
    /// kaihuman auth-worker refresh URL (`https://auth.kaihuman.com/refresh`); empty: an
    /// expired sign-in token means signing in again.
    #[serde(default)]
    pub refresh_url: String,
    /// Prefilled target: `owner/name`, branch (empty: the repo's default) and folder.
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default = "default_github_path")]
    pub path: String,
    /// Override for tests / GitHub Enterprise.
    #[serde(default = "default_github_api_base")]
    pub api_base: String,
}

impl Default for GithubConfig {
    fn default() -> Self {
        Self {
            token_env: default_github_token_env(),
            login_url: String::new(),
            refresh_url: String::new(),
            repo: String::new(),
            branch: String::new(),
            path: default_github_path(),
            api_base: default_github_api_base(),
        }
    }
}

fn default_github_token_env() -> String {
    "GITHUB_TOKEN".into()
}
fn default_github_path() -> String {
    "emails".into()
}
fn default_github_api_base() -> String {
    "https://api.github.com".into()
}

impl Config {
    /// Load from `EMAIL_CONFIG_TOML` or the `EMAIL_CONFIG` path (default `./config.toml`),
    /// then apply `EMAIL_BIND` / `EMAIL_DB_PATH` overrides.
    pub fn load() -> Result<Self, ConfigError> {
        Self::load_with(|k| std::env::var(k).ok())
    }

    /// [`Config::load`] with an injectable env lookup.
    pub fn load_with(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let mut cfg = if let Some(text) = lookup(ENV_CONFIG_TOML).filter(|s| !s.trim().is_empty()) {
            Self::from_toml_str(&text)?
        } else {
            let path = lookup(ENV_CONFIG_PATH).unwrap_or_else(|| DEFAULT_CONFIG_PATH.into());
            Self::from_path(Path::new(&path))?
        };
        cfg.apply_env_overrides(&lookup);
        Ok(cfg)
    }

    /// `EMAIL_BIND` -> `server.bind`, `EMAIL_DB_PATH` -> `server.db_path` (non-blank only).
    pub fn apply_env_overrides(&mut self, lookup: &impl Fn(&str) -> Option<String>) {
        if let Some(v) = lookup(ENV_BIND).filter(|s| !s.trim().is_empty()) {
            self.server.bind = v.trim().to_string();
        }
        if let Some(v) = lookup(ENV_DB_PATH).filter(|s| !s.trim().is_empty()) {
            self.server.db_path = PathBuf::from(v.trim());
        }
    }

    pub fn from_path(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml_str(&text)
    }

    pub fn from_toml_str(text: &str) -> Result<Self, ConfigError> {
        let mut cfg: Config = toml::from_str(text)?;
        cfg.apply_gmail_defaults();
        cfg.validate()?;
        Ok(cfg)
    }

    /// Implicit provider `gmail` (type `gmail_smtp`) unless defined explicitly; with no
    /// identities, the Gmail address becomes the default identity.
    fn apply_gmail_defaults(&mut self) {
        self.providers
            .entry(GMAIL_PROVIDER.to_string())
            .or_insert(ProviderConfig::GmailSmtp {
                host: default_gmail_smtp_host(),
                port: default_smtp_port(),
            });
        let addr = self.gmail.username.trim().to_string();
        if !addr.contains('@') {
            return;
        }
        let want_default = self.gmail.default_identity || self.identities.is_empty();
        if let Some(pos) = self
            .identities
            .iter()
            .position(|i| i.email.trim().eq_ignore_ascii_case(&addr))
        {
            if want_default {
                for (i, id) in self.identities.iter_mut().enumerate() {
                    id.default = i == pos;
                }
            }
            return;
        }
        if want_default {
            for id in &mut self.identities {
                id.default = false;
            }
        } else if !self.identities.is_empty() && !self.identities.iter().any(|i| i.default) {
            // Opt-out: Gmail goes first in the list, so pin the first custom one.
            self.identities[0].default = true;
        }
        self.identities.insert(
            0,
            Identity {
                email: addr,
                name: String::new(),
                provider: GMAIL_PROVIDER.to_string(),
                default: want_default,
                signature: None,
            },
        );
    }

    fn validate(&self) -> Result<(), ConfigError> {
        for id in &self.identities {
            if !self.providers.contains_key(&id.provider) {
                return Err(ConfigError::Invalid(format!(
                    "identity {} references unknown provider `{}`",
                    id.email, id.provider
                )));
            }
            if !id.email.contains('@') {
                return Err(ConfigError::Invalid(format!(
                    "identity email `{}` is not an address",
                    id.email
                )));
            }
        }
        if self.identities.iter().filter(|i| i.default).count() > 1 {
            return Err(ConfigError::Invalid(
                "more than one identity has default = true".into(),
            ));
        }
        for c in &self.agent.anthropic_cidrs {
            if crate::agent::net::Cidr::parse(c).is_none() {
                return Err(ConfigError::Invalid(format!(
                    "agent.anthropic_cidrs: `{c}` is not a CIDR"
                )));
            }
        }
        let engine = crate::workflow::Engine::from_config(self).map_err(ConfigError::Invalid)?;
        let _ = self.engine.set(std::sync::Arc::new(engine));
        Ok(())
    }

    /// Compiled grouping / needs-action engine (built at load; rebuilt if absent).
    pub fn engine(&self) -> std::sync::Arc<crate::workflow::Engine> {
        std::sync::Arc::clone(self.engine.get_or_init(|| {
            std::sync::Arc::new(crate::workflow::Engine::from_config(self).unwrap_or_default())
        }))
    }

    /// The `default = true` identity, else the first one.
    pub fn default_identity(&self) -> Option<&Identity> {
        self.identities
            .iter()
            .find(|i| i.default)
            .or_else(|| self.identities.first())
    }

    /// Case-insensitive identity lookup by address.
    pub fn identity(&self, email: &str) -> Option<&Identity> {
        self.identities
            .iter()
            .find(|i| i.email.eq_ignore_ascii_case(email.trim()))
    }

    /// The user's own addresses: identities, then the Gmail login (the set the start-up
    /// `stats::rebuild` uses, so readers that call `stats::ensure` with it never rebuild).
    pub fn own_addresses(&self) -> Vec<String> {
        self.identities
            .iter()
            .map(|i| i.email.clone())
            .chain([self.gmail.username.clone()])
            .collect()
    }

    /// True when `addr` is one of the user's own addresses (identities or Gmail login).
    pub fn is_own_address(&self, addr: &str) -> bool {
        self.identity(addr).is_some() || self.gmail.username.eq_ignore_ascii_case(addr.trim())
    }

    pub fn gmail_app_password(&self) -> Result<String, ConfigError> {
        resolve_secret(&self.gmail.app_password_env)
    }

    pub fn auth_token(&self) -> Result<String, ConfigError> {
        resolve_secret(&self.server.auth_token_env)
    }
}

/// Read the secret stored in env var `env_name`.
pub fn resolve_secret(env_name: &str) -> Result<String, ConfigError> {
    resolve_secret_with(env_name, |k| std::env::var(k).ok())
}

/// Like [`resolve_secret`] with an injectable lookup (tests, alternate stores).
pub fn resolve_secret_with(
    env_name: &str,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<String, ConfigError> {
    if env_name.is_empty() {
        return Err(ConfigError::MissingSecret("<empty env name>".into()));
    }
    // `*_env` must name a variable (UPPER_SNAKE). Anything else is likely a pasted
    // secret value: never echo it back into logs.
    if !is_env_name(env_name) {
        return Err(ConfigError::MissingSecret(
            "<value is not an env var name; put the NAME (e.g. CF_EMAIL_TOKEN) in config and the secret in that env var>".into(),
        ));
    }
    match lookup(env_name) {
        Some(v) if !v.trim().is_empty() => Ok(v),
        _ => Err(ConfigError::MissingSecret(env_name.into())),
    }
}

fn is_env_name(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some('A'..='Z' | '_'))
        && chars.all(|c| matches!(c, 'A'..='Z' | '0'..='9' | '_'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_value_in_env_field_is_never_echoed() {
        let pasted = "cfut_abcDEF123secretvalue";
        let err = resolve_secret_with(pasted, |_| Some("x".into())).unwrap_err();
        assert!(!err.to_string().contains(pasted));
        assert!(resolve_secret_with("CF_EMAIL_TOKEN", |_| Some("x".into())).is_ok());
    }

    const EXAMPLE: &str = include_str!("../../config.example.toml");

    const MIN: &str = "[gmail]\nusername=\"me@gmail.com\"\n";

    #[test]
    fn push_section_defaults_and_overrides() {
        let cfg = Config::from_toml_str(MIN).unwrap();
        assert!(
            cfg.push.enabled && cfg.push.subject.is_empty() && cfg.push.vapid_key_env.is_empty()
        );
        let t = format!(
            "{MIN}[push]\nenabled=false\nsubject=\"mailto:x@y.z\"\nvapid_key_env=\"VAPID_KEY\"\n"
        );
        let cfg = Config::from_toml_str(&t).unwrap();
        assert!(!cfg.push.enabled);
        assert_eq!(cfg.push.subject, "mailto:x@y.z");
        assert_eq!(cfg.push.vapid_key_env, "VAPID_KEY");
    }

    #[test]
    fn push_apns_defaults_and_overrides() {
        let cfg = Config::from_toml_str(MIN).unwrap();
        assert!(cfg.push.apns_key_env.is_empty());
        assert!(cfg.push.apns_key_id.is_empty() && cfg.push.apns_team_id.is_empty());
        assert_eq!(cfg.push.apns_topic, "com.kaihuman.mail");
        let t = format!(
            "{MIN}[push]\napns_key_env=\"APNS_KEY\"\napns_key_id=\"ABC123DEFG\"\n\
             apns_team_id=\"TEAM123456\"\napns_topic=\"com.example.mail\"\n"
        );
        let cfg = Config::from_toml_str(&t).unwrap();
        assert!(cfg.push.enabled);
        assert_eq!(cfg.push.apns_key_env, "APNS_KEY");
        assert_eq!(cfg.push.apns_key_id, "ABC123DEFG");
        assert_eq!(cfg.push.apns_team_id, "TEAM123456");
        assert_eq!(cfg.push.apns_topic, "com.example.mail");
    }

    #[test]
    fn no_identities_defaults_to_gmail() {
        let cfg = Config::from_toml_str(MIN).unwrap();
        assert_eq!(cfg.identities.len(), 1);
        let id = cfg.default_identity().unwrap();
        assert_eq!(
            (id.email.as_str(), id.provider.as_str()),
            ("me@gmail.com", "gmail")
        );
        assert_eq!(
            cfg.providers["gmail"],
            ProviderConfig::GmailSmtp {
                host: "smtp.gmail.com".into(),
                port: 587
            }
        );
    }

    #[test]
    fn identity_may_name_implicit_gmail_provider() {
        let toml = format!("{MIN}[[identities]]\nemail=\"a@b.com\"\nprovider=\"gmail\"\n");
        let cfg = Config::from_toml_str(&toml).unwrap();
        assert_eq!(cfg.identities.len(), 2);
        assert_eq!(cfg.identities[1].email, "a@b.com");
    }

    const CUSTOM: &str = "[providers.r]\ntype=\"resend\"\napi_key_env=\"K\"\n[[identities]]\nemail=\"a@b.com\"\nprovider=\"r\"\ndefault=true\n";

    #[test]
    fn gmail_identity_always_present_and_default() {
        let cfg = Config::from_toml_str(&format!("{MIN}{CUSTOM}")).unwrap();
        assert_eq!(cfg.identities.len(), 2);
        assert_eq!(cfg.identities[0].email, "me@gmail.com");
        assert_eq!(cfg.identities[0].provider, "gmail");
        let d = cfg.default_identity().unwrap();
        assert_eq!(d.email, "me@gmail.com");
        assert_eq!(cfg.identities.iter().filter(|i| i.default).count(), 1);
        assert!(cfg.is_own_address("A@B.com"));
    }

    #[test]
    fn gmail_default_identity_opt_out() {
        let toml = format!("[gmail]\nusername=\"me@gmail.com\"\ndefault_identity=false\n{CUSTOM}");
        let cfg = Config::from_toml_str(&toml).unwrap();
        assert_eq!(cfg.identities.len(), 2);
        assert!(cfg.identities.iter().any(|i| i.email == "me@gmail.com"));
        assert_eq!(cfg.default_identity().unwrap().email, "a@b.com");
        let toml = "[gmail]\nusername=\"me@gmail.com\"\ndefault_identity=false\n";
        let cfg = Config::from_toml_str(toml).unwrap();
        assert_eq!(cfg.identities.len(), 1);
        assert_eq!(cfg.default_identity().unwrap().email, "me@gmail.com");
    }

    #[test]
    fn explicit_gmail_address_identity_not_duplicated() {
        let toml = format!(
            "{MIN}{CUSTOM}[[identities]]\nemail=\"ME@gmail.com\"\nname=\"Me\"\nprovider=\"r\"\n"
        );
        let cfg = Config::from_toml_str(&toml).unwrap();
        assert_eq!(cfg.identities.len(), 2);
        let g = cfg.identity("me@gmail.com").unwrap();
        assert_eq!((g.name.as_str(), g.provider.as_str()), ("Me", "r"));
        assert!(g.default);
        assert!(!cfg.identity("a@b.com").unwrap().default);
    }

    #[test]
    fn explicit_identities_are_unchanged() {
        let toml = format!(
            "{MIN}[providers.r]\ntype=\"resend\"\napi_key_env=\"K\"\n[[identities]]\nemail=\"a@b.com\"\nprovider=\"r\"\n"
        );
        let cfg = Config::from_toml_str(&toml).unwrap();
        assert_eq!(cfg.identities.len(), 2);
        assert_eq!(cfg.identities[1].provider, "r");
        assert!(
            Config::from_toml_str(&format!(
                "{MIN}[[identities]]\nemail=\"a@b.com\"\nprovider=\"nope\"\n"
            ))
            .is_err()
        );
    }

    #[test]
    fn parses_example() {
        let cfg = Config::from_toml_str(EXAMPLE).unwrap();
        assert_eq!(cfg.gmail.imap_port, 993);
        assert_eq!(cfg.providers.len(), 4, "3 explicit + implicit gmail");
        assert!(matches!(
            cfg.providers["ses"],
            ProviderConfig::SesSmtp { port: 587, .. }
        ));
        assert!(cfg.identities.iter().any(|i| i.provider == "gmail"));
        assert!(cfg.is_own_address("YOU@domain-b.com"));
        assert!(!cfg.is_own_address("stranger@x.com"));
        assert_eq!(cfg.server.db_path, PathBuf::from("./data/mail.db"));
        assert_eq!(cfg.server.auth_token_env, "APP_TOKEN");
    }

    #[test]
    fn defaults_minimal() {
        let cfg = Config::from_toml_str("[gmail]\nusername = \"me@gmail.com\"\n").unwrap();
        assert_eq!(cfg.server.bind, "127.0.0.1:8080");
        assert_eq!(cfg.gmail.app_password_env, "GMAIL_APP_PASSWORD");
        assert!(!cfg.ai.enabled);
        assert!(cfg.ai.api_key().is_none());
        assert_eq!(cfg.ai.provider_kind(), AiProvider::Anthropic);
        assert_eq!(cfg.ai.base_url(), "https://api.anthropic.com");
        assert_eq!(cfg.ai.triage_model(), DEFAULT_TRIAGE_MODEL);
        assert_eq!(cfg.ai.draft_model(), DEFAULT_DRAFT_MODEL);
        assert!(!cfg.calendar.enabled);
        assert_eq!(cfg.calendar.days, 7);
        assert_eq!(cfg.calendar.calendar_id, "primary");
        assert_eq!(cfg.calendar.public_origin, "");
        assert_eq!(cfg.calendar.token_key_env, "CAL_TOKEN_KEY");
        assert_eq!(
            cfg.calendar.auth_url,
            "https://accounts.google.com/o/oauth2/v2/auth"
        );
        assert_eq!(
            cfg.calendar.revoke_url,
            "https://oauth2.googleapis.com/revoke"
        );
        assert_eq!(cfg.default_identity().unwrap().provider, "gmail");
    }

    #[test]
    fn parses_groups_and_workflow() {
        let t = "[gmail]\nusername='a@b.c'\n[workflow]\nspam_limit = 20\nbuiltin_groups = false\n\
                 [[groups]]\nkind = 'jira'\nfrom = '@jira\\.example\\.com$'\nsubject = '\\[(?P<proj>[A-Z]+)-'\n\
                 key = 'jira:{proj}'\ntitle = 'Jira {proj}'\n";
        let cfg = Config::from_toml_str(t).unwrap();
        assert_eq!(cfg.workflow.spam_limit, 20);
        assert!(!cfg.workflow.builtin_groups && cfg.workflow.group_bulk_by_domain);
        assert_eq!(cfg.groups[0].key, "jira:{proj}");
        assert_eq!(cfg.workflow.needs_action_reasons.len(), 5);
        assert_eq!(cfg.workflow.trash_delay_secs, 10);
        let bad = "[gmail]\nusername='a@b.c'\n[[groups]]\nkind='x'\nfrom='('\nkey='x'\n";
        assert!(matches!(
            Config::from_toml_str(bad),
            Err(ConfigError::Invalid(_))
        ));
    }

    #[test]
    fn rejects_unknown_provider() {
        let t = "[gmail]\nusername='a@b.c'\n[[identities]]\nemail='x@y.z'\nprovider='nope'\n";
        assert!(matches!(
            Config::from_toml_str(t),
            Err(ConfigError::Invalid(_))
        ));
    }

    #[test]
    fn env_overrides_bind_and_db_path() {
        let toml = "[gmail]\nusername = \"me@gmail.com\"\n";
        let lookup = |k: &str| match k {
            ENV_CONFIG_TOML => Some(toml.to_string()),
            ENV_BIND => Some("0.0.0.0:8080".to_string()),
            ENV_DB_PATH => Some("/data/mail.db".to_string()),
            _ => None,
        };
        let cfg = Config::load_with(lookup).unwrap();
        assert_eq!(cfg.server.bind, "0.0.0.0:8080");
        assert_eq!(cfg.server.db_path, PathBuf::from("/data/mail.db"));
    }

    #[test]
    fn env_overrides_absent_or_blank_keep_file_values() {
        let toml = "[gmail]\nusername = \"me@gmail.com\"\n[server]\nbind = \"1.2.3.4:1\"\n";
        let lookup = |k: &str| match k {
            ENV_CONFIG_TOML => Some(toml.to_string()),
            ENV_BIND => Some("  ".to_string()),
            _ => None,
        };
        let cfg = Config::load_with(lookup).unwrap();
        assert_eq!(cfg.server.bind, "1.2.3.4:1");
        assert_eq!(cfg.server.db_path, PathBuf::from("./data/mail.db"));
    }

    #[test]
    fn secret_resolution() {
        let lookup = |k: &str| match k {
            "SET" => Some("s3cret".to_string()),
            "BLANK" => Some("  ".to_string()),
            _ => None,
        };
        assert_eq!(resolve_secret_with("SET", lookup).unwrap(), "s3cret");
        assert!(resolve_secret_with("BLANK", lookup).is_err());
        assert!(resolve_secret_with("MISSING", lookup).is_err());
    }
}
