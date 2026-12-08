//! async-imap TLS session with X-GM-* fetch/store, APPEND and X-GM-RAW search.
//!
//! async-imap's `Fetch` does not expose `X-GM-THRID`, so FETCH runs as a raw command
//! and untagged responses are decoded with imap-proto ([`fetched_from_response`]).

use std::sync::Arc;

use anyhow::{Context, anyhow};
use futures::TryStreamExt;
use imap_proto::{AttributeValue, Response, Status};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls;

use crate::config::GmailConfig;

/// Logged-in IMAP session over TLS.
pub type ImapSession = async_imap::Session<TlsStream<TcpStream>>;

/// Items fetched for full ingestion (spec §7.1).
pub const FETCH_FULL: &str =
    "(UID FLAGS INTERNALDATE X-GM-MSGID X-GM-THRID X-GM-LABELS BODY.PEEK[])";
/// Items fetched for flag/label refresh of known messages.
pub const FETCH_FLAGS: &str = "(UID FLAGS X-GM-MSGID X-GM-THRID X-GM-LABELS)";

/// Messages above this size are ingested as headers plus a stub body.
pub const MAX_MESSAGE_BYTES: u64 = 25 * 1024 * 1024;
/// Upper bound on the full bodies requested by one FETCH.
pub const MAX_CHUNK_BYTES: u64 = 32 * 1024 * 1024;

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

    /// TLS connect (webpki roots) and LOGIN with the App Password.
    pub async fn connect(&self, password: &str) -> anyhow::Result<ImapSession> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let tcp = TcpStream::connect((self.host.as_str(), self.port))
            .await
            .with_context(|| format!("connecting {}:{}", self.host, self.port))?;
        let name = rustls::pki_types::ServerName::try_from(self.host.clone())?;
        let stream = TlsConnector::from(Arc::new(tls))
            .connect(name, tcp)
            .await
            .context("TLS handshake")?;
        let mut client = async_imap::Client::new(stream);
        client
            .read_response()
            .await?
            .ok_or_else(|| anyhow!("no IMAP greeting"))?;
        client
            .login(&self.username, password)
            .await
            .map_err(|(e, _)| anyhow!("IMAP login failed: {e}"))
    }
}

/// One decoded `* n FETCH (...)` response.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FetchedMessage {
    pub uid: u32,
    pub gm_msgid: u64,
    pub gm_thrid: u64,
    pub labels: Vec<String>,
    pub flags: Vec<String>,
    /// INTERNALDATE as Unix seconds.
    pub internal_date: Option<i64>,
    pub modseq: Option<u64>,
    /// Full RFC 822 bytes (only with [`FETCH_FULL`]).
    pub raw: Option<Vec<u8>>,
}

impl FetchedMessage {
    pub fn is_seen(&self) -> bool {
        self.flags.iter().any(|f| f.eq_ignore_ascii_case("\\Seen"))
    }
}

/// Decode a FETCH response. `None` for other responses or when UID / X-GM ids are missing.
pub fn fetched_from_response(resp: &Response<'_>) -> Option<FetchedMessage> {
    let Response::Fetch(_, attrs) = resp else {
        return None;
    };
    let mut m = FetchedMessage::default();
    let (mut uid, mut msgid, mut thrid) = (None, None, None);
    for a in attrs {
        match a {
            AttributeValue::Uid(u) => uid = Some(*u),
            AttributeValue::GmailMsgId(v) => msgid = Some(*v),
            AttributeValue::GmailThrId(v) => thrid = Some(*v),
            AttributeValue::GmailLabels(l) => {
                m.labels = l.iter().map(|s| super::labels::normalize(s)).collect()
            }
            AttributeValue::Flags(f) => m.flags = f.iter().map(|s| s.to_string()).collect(),
            AttributeValue::InternalDate(d) => m.internal_date = parse_internal_date(d),
            AttributeValue::ModSeq(v) => m.modseq = Some(*v),
            AttributeValue::Rfc822(Some(b)) => m.raw = Some(b.to_vec()),
            AttributeValue::BodySection { data: Some(b), .. } => m.raw = Some(b.to_vec()),
            _ => {}
        }
    }
    m.uid = uid?;
    m.gm_msgid = msgid?;
    m.gm_thrid = thrid?;
    Some(m)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Days since 1970-01-01 for a proleptic Gregorian date (Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Parse IMAP `date-time` (`" 7-Jul-2025 02:44:25 -0700"`) into Unix seconds.
pub fn parse_internal_date(s: &str) -> Option<i64> {
    let mut parts = s.split_whitespace();
    let date = parts.next()?;
    let time = parts.next()?;
    let zone = parts.next()?;
    let mut dp = date.split('-');
    let day: i64 = dp.next()?.parse().ok()?;
    let mon = dp.next()?;
    let month = MONTHS.iter().position(|m| m.eq_ignore_ascii_case(mon))? as i64 + 1;
    let year: i64 = dp.next()?.parse().ok()?;
    let mut tp = time.split(':').map(|p| p.parse::<i64>().ok());
    let (h, mi, sec) = (tp.next()??, tp.next()??, tp.next()??);
    if zone.len() != 5 {
        return None;
    }
    let sign = match &zone[..1] {
        "+" => 1,
        "-" => -1,
        _ => return None,
    };
    let zh: i64 = zone[1..3].parse().ok()?;
    let zm: i64 = zone[3..5].parse().ok()?;
    let local = days_from_civil(year, month, day) * 86_400 + h * 3600 + mi * 60 + sec;
    Some(local - sign * (zh * 3600 + zm * 60))
}

/// IMAP SEARCH date (`1-Jan-2026`) for `unix` seconds (UTC).
pub fn imap_date(unix: i64) -> String {
    let (y, m, d) = civil_from_days(unix.div_euclid(86_400));
    format!("{d}-{}-{y}", MONTHS[(m - 1) as usize])
}

/// SEARCH `SINCE` date for a backfill window of `months` (30-day months).
pub fn since_date(now_unix: i64, months: u32) -> String {
    imap_date(now_unix - i64::from(months) * 30 * 86_400)
}

/// Compact UID set: `[1,2,3,7,9,10]` → `1:3,7,9:10`.
pub fn uid_set(uids: &[u32]) -> String {
    let mut v = uids.to_vec();
    v.sort_unstable();
    v.dedup();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < v.len() {
        let start = v[i];
        let mut end = start;
        while i + 1 < v.len() && v[i + 1] == end + 1 {
            i += 1;
            end = v[i];
        }
        out.push(if start == end {
            start.to_string()
        } else {
            format!("{start}:{end}")
        });
        i += 1;
    }
    out.join(",")
}

/// UIDs per STORE: keeps command lines short for scattered bulk sets.
pub const STORE_CHUNK: usize = 500;

/// [`uid_set`]s of at most [`STORE_CHUNK`] UIDs each (sorted, deduplicated).
pub fn uid_sets(uids: &[u32]) -> Vec<String> {
    let mut v = uids.to_vec();
    v.sort_unstable();
    v.dedup();
    v.chunks(STORE_CHUNK).map(uid_set).collect()
}

/// A command the server answered with a tagged NO/BAD (or that was refused
/// locally before sending): the session is still usable.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct Rejected(pub String);

/// IMAP quoted string (escapes `\` and `"`).
pub fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Parenthesized X-GM-LABELS list. System labels (`\Inbox`) go bare, others are
/// modified-UTF-7 encoded and quoted.
pub fn label_list(labels: &[String]) -> String {
    let items: Vec<String> = labels
        .iter()
        .map(|l| {
            if l.starts_with('\\') && l[1..].chars().all(|c| c.is_ascii_alphanumeric()) {
                l.clone()
            } else {
                quote(&super::labels::encode(l))
            }
        })
        .collect();
    format!("({})", items.join(" "))
}

/// How one chunk of UIDs is fetched: batches of full messages and oversized UIDs (headers only).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct FetchPlan {
    pub full: Vec<Vec<u32>>,
    pub oversized: Vec<u32>,
}

/// Split `uids` by `sizes` (`(uid, RFC822.SIZE)`): over [`MAX_MESSAGE_BYTES`] or of unknown size
/// = oversized; the rest in batches of at most [`MAX_CHUNK_BYTES`] total.
pub fn plan_fetch(uids: &[u32], sizes: &[(u32, u64)]) -> FetchPlan {
    let mut plan = FetchPlan::default();
    let (mut cur, mut total) = (Vec::new(), 0u64);
    for uid in uids {
        let size = sizes.iter().find(|(u, _)| u == uid).map(|(_, n)| *n);
        match size {
            Some(n) if n <= MAX_MESSAGE_BYTES => {
                if !cur.is_empty() && total + n > MAX_CHUNK_BYTES {
                    plan.full.push(std::mem::take(&mut cur));
                    total = 0;
                }
                cur.push(*uid);
                total += n;
            }
            _ => plan.oversized.push(*uid),
        }
    }
    if !cur.is_empty() {
        plan.full.push(cur);
    }
    plan
}

/// Header block of an oversized message followed by a short stub body.
pub fn stub_message(header: &[u8], size: Option<u64>) -> Vec<u8> {
    let mut out = header.to_vec();
    while out.ends_with(b"\r\n") {
        out.truncate(out.len() - 2);
    }
    out.extend_from_slice(b"\r\n\r\n");
    let mb = size.map_or_else(
        || "unknown".to_string(),
        |n| format!("{} MB", n / (1024 * 1024)),
    );
    out.extend_from_slice(
        format!("[Message too large to download ({mb}); open it in Gmail.]\r\n").as_bytes(),
    );
    out
}

/// True when `raw` is a [`stub_message`] (the message was over the size cap).
pub fn is_stub(raw: &[u8]) -> bool {
    let tail = &raw[raw.len().saturating_sub(160)..];
    tail.ends_with(b"open it in Gmail.]\r\n")
        && tail.windows(STUB_MARK.len()).any(|w| w == STUB_MARK)
}

const STUB_MARK: &[u8] = b"[Message too large to download (";

/// `UID FETCH <set> (RFC822.SIZE)` as `(uid, size)`.
async fn uid_fetch_sizes(session: &mut ImapSession, set: &str) -> anyhow::Result<Vec<(u32, u64)>> {
    let cmd = format!("UID FETCH {set} (UID RFC822.SIZE)");
    let id = session.run_command(&cmd).await?;
    let mut out = Vec::new();
    loop {
        let resp = session.read_response().await?.ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                format!("connection closed during `{cmd}`"),
            )
        })?;
        match resp.parsed() {
            Response::Done { tag, status, .. } if *tag == id => {
                if *status != Status::Ok {
                    return Err(Rejected(format!("`{cmd}` failed: {status:?}")).into());
                }
                return Ok(out);
            }
            Response::Fetch(_, attrs) => {
                let uid = attrs.iter().find_map(|a| match a {
                    AttributeValue::Uid(u) => Some(*u),
                    _ => None,
                });
                let size = attrs.iter().find_map(|a| match a {
                    AttributeValue::Rfc822Size(n) => Some(u64::from(*n)),
                    _ => None,
                });
                if let (Some(u), Some(n)) = (uid, size) {
                    out.push((u, n));
                }
            }
            _ => {}
        }
    }
}

/// Like [`uid_fetch`] with `items` = a full-body item list (containing `BODY.PEEK[]`), but
/// asks `RFC822.SIZE` first: oversized messages come back as headers + stub, and full
/// bodies are requested in batches of at most [`MAX_CHUNK_BYTES`].
pub async fn uid_fetch_capped(
    session: &mut ImapSession,
    uids: &[u32],
    items: &str,
) -> anyhow::Result<Vec<FetchedMessage>> {
    if uids.is_empty() {
        return Ok(Vec::new());
    }
    let sizes = uid_fetch_sizes(session, &uid_set(uids)).await?;
    let plan = plan_fetch(uids, &sizes);
    let mut out = Vec::new();
    for batch in &plan.full {
        out.extend(uid_fetch(session, &uid_set(batch), items).await?);
    }
    if !plan.oversized.is_empty() {
        let header_items = items.replace("BODY.PEEK[]", "BODY.PEEK[HEADER]<0.65536>");
        for mut m in uid_fetch(session, &uid_set(&plan.oversized), &header_items).await? {
            let header = m.raw.as_deref().unwrap_or_default();
            if header.is_empty() {
                // No header came back: skip so a later sync retries, never ingest a headerless stub.
                continue;
            }
            let size = sizes.iter().find(|(u, _)| *u == m.uid).map(|(_, n)| *n);
            m.raw = Some(stub_message(header, size));
            out.push(m);
        }
    }
    out.sort_by_key(|m| m.uid);
    Ok(out)
}

/// `UID FETCH <set> <items>`, decoding each untagged FETCH with imap-proto.
pub async fn uid_fetch(
    session: &mut ImapSession,
    set: &str,
    items: &str,
) -> anyhow::Result<Vec<FetchedMessage>> {
    run_collect(session, &format!("UID FETCH {set} {items}")).await
}

/// Run a command and collect decoded FETCH responses until its tagged completion.
async fn run_collect(session: &mut ImapSession, cmd: &str) -> anyhow::Result<Vec<FetchedMessage>> {
    let id = session.run_command(cmd).await?;
    let mut out = Vec::new();
    loop {
        let resp = session.read_response().await?.ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                format!("connection closed during `{cmd}`"),
            )
        })?;
        match resp.parsed() {
            Response::Done {
                tag,
                status,
                outcome,
            } if *tag == id => {
                if *status != Status::Ok {
                    return Err(Rejected(format!(
                        "`{cmd}` failed: {:?} {}",
                        status,
                        outcome.information.as_deref().unwrap_or("")
                    ))
                    .into());
                }
                return Ok(out);
            }
            r => {
                if let Some(m) = fetched_from_response(r) {
                    out.push(m);
                }
            }
        }
    }
}

/// `UID STORE <uids> +X-GM-LABELS (add)` then `-X-GM-LABELS (remove)`.
pub async fn store_labels(
    session: &mut ImapSession,
    uids: &[u32],
    add: &[String],
    remove: &[String],
) -> anyhow::Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    for set in uid_sets(uids) {
        for (op, labels) in [("+", add), ("-", remove)] {
            if labels.is_empty() {
                continue;
            }
            let q = format!("{op}X-GM-LABELS {}", label_list(labels));
            let stream = session.uid_store(&set, &q).await?;
            let _: Vec<_> = stream.try_collect().await?;
        }
    }
    Ok(())
}

/// `UID STORE <uids> +FLAGS (add)` then `-FLAGS (remove)` (system flags, e.g. `\Seen`).
pub async fn store_flags(
    session: &mut ImapSession,
    uids: &[u32],
    add: &[String],
    remove: &[String],
) -> anyhow::Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    for set in uid_sets(uids) {
        for (op, flags) in [("+", add), ("-", remove)] {
            if flags.is_empty() {
                continue;
            }
            if flags
                .iter()
                .any(|f| !f.starts_with('\\') || !f[1..].chars().all(|c| c.is_ascii_alphanumeric()))
            {
                return Err(Rejected(format!("invalid flag list {flags:?}")).into());
            }
            let q = format!("{op}FLAGS.SILENT ({})", flags.join(" "));
            let stream = session.uid_store(&set, &q).await?;
            let _: Vec<_> = stream.try_collect().await?;
        }
    }
    Ok(())
}

/// `UID SEARCH <query>` in the selected mailbox, sorted.
pub async fn uid_search(session: &mut ImapSession, query: &str) -> anyhow::Result<Vec<u32>> {
    let mut uids: Vec<u32> = session.uid_search(query).await?.into_iter().collect();
    uids.sort_unstable();
    Ok(uids)
}

/// `LIST "" "*"`: raw (wire-form) mailbox names with their attributes as strings.
pub async fn list_mailboxes(
    session: &mut ImapSession,
) -> anyhow::Result<Vec<(String, Vec<String>)>> {
    use async_imap::types::NameAttribute as N;
    let names: Vec<_> = session
        .list(Some(""), Some("*"))
        .await?
        .try_collect()
        .await?;
    let list: Vec<(String, Vec<String>)> = names
        .iter()
        .map(|n| {
            let attrs = n
                .attributes()
                .iter()
                .map(|a| match a {
                    N::All => "\\All".to_string(),
                    N::Sent => "\\Sent".to_string(),
                    N::Junk => "\\Junk".to_string(),
                    N::Trash => "\\Trash".to_string(),
                    N::Drafts => "\\Drafts".to_string(),
                    N::Flagged => "\\Flagged".to_string(),
                    N::Archive => "\\Archive".to_string(),
                    N::NoSelect => "\\Noselect".to_string(),
                    N::Extension(s) => s.to_string(),
                    _ => String::new(),
                })
                .collect();
            (n.name().to_string(), attrs)
        })
        .collect();
    Ok(list)
}

/// `CREATE <label>` (modified UTF-7). A tagged NO (label exists) is [`Rejected`].
pub async fn create_label(session: &mut ImapSession, label: &str) -> anyhow::Result<()> {
    if label.contains(['\r', '\n']) {
        return Err(Rejected("label must be a single line".into()).into());
    }
    match session.create(super::labels::encode(label)).await {
        Ok(()) => Ok(()),
        Err(e @ (async_imap::error::Error::No(_) | async_imap::error::Error::Bad(_))) => {
            Err(Rejected(format!("CREATE failed: {e}")).into())
        }
        Err(e) => Err(e.into()),
    }
}

/// `APPEND <sent mailbox> (\Seen) {raw}`.
pub async fn append_sent(
    session: &mut ImapSession,
    mailbox: &str,
    raw: &[u8],
) -> anyhow::Result<()> {
    session.append(mailbox, Some("(\\Seen)"), None, raw).await?;
    Ok(())
}

/// `UID SEARCH X-GM-RAW "<query>"` (Gmail search syntax) in the selected mailbox.
pub async fn search_raw(session: &mut ImapSession, query: &str) -> anyhow::Result<Vec<u32>> {
    if !query.is_ascii() || query.contains(['\r', '\n']) {
        return Err(Rejected("X-GM-RAW query must be single-line ASCII".into()).into());
    }
    let mut uids: Vec<u32> = session
        .uid_search(format!("X-GM-RAW {}", quote(query)))
        .await?
        .into_iter()
        .collect();
    uids.sort_unstable();
    Ok(uids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_is_recognised_and_real_mail_is_not() {
        let stub = stub_message(b"Subject: big\r\n\r\n", Some(30 * 1024 * 1024));
        assert!(is_stub(&stub));
        assert!(!is_stub(b"Subject: x\r\n\r\nhello\r\n"));
        assert!(!is_stub(b""));
    }

    fn parse_one(bytes: &[u8]) -> Option<FetchedMessage> {
        let (_, resp) = Response::parse(bytes).expect("parses");
        fetched_from_response(&resp)
    }

    #[test]
    fn decodes_gmail_fetch() {
        let body = b"Subject: hi\r\n\r\nbody\r\n";
        let mut wire = format!(
            "* 12 FETCH (X-GM-THRID 1278455344230334865 X-GM-MSGID 1278455344230334866 \
             X-GM-LABELS (\\Inbox \"c/needs-answer\" Work) UID 4807 MODSEQ (5530) \
             FLAGS (\\Seen \\Flagged) INTERNALDATE \"17-Jul-2025 02:44:25 -0700\" BODY[] {{{}}}\r\n",
            body.len()
        )
        .into_bytes();
        wire.extend_from_slice(body);
        wire.extend_from_slice(b")\r\n");
        let m = parse_one(&wire).unwrap();
        assert_eq!(m.uid, 4807);
        assert_eq!(m.gm_thrid, 1_278_455_344_230_334_865);
        assert_eq!(m.gm_msgid, 1_278_455_344_230_334_866);
        assert_eq!(m.labels, vec!["\\Inbox", "c/needs-answer", "Work"]);
        assert!(m.is_seen());
        assert_eq!(m.modseq, Some(5530));
        assert_eq!(m.internal_date, Some(1_752_745_465));
        assert_eq!(m.raw.as_deref(), Some(&body[..]));
    }

    #[test]
    fn decodes_real_gmail_label_quoting() {
        // Gmail (German UI) quotes system labels with an escaped backslash, sends
        // plain user labels as atoms and non-ASCII labels in modified UTF-7.
        let m = parse_one(
            b"* 7 FETCH (X-GM-THRID 1849 X-GM-MSGID 1850 X-GM-LABELS (\"\\\\Important\" \"\\\\Inbox\" \
              \\Starred Arbeit \"c/feed\" \"Gesch&AOQ-ft\" \"a\\\"b\") UID 31 FLAGS ())\r\n",
        )
        .unwrap();
        assert_eq!(
            m.labels,
            vec![
                "\\Important",
                "\\Inbox",
                "\\Starred",
                "Arbeit",
                "c/feed",
                "Gesch\u{e4}ft",
                "a\"b"
            ]
        );
        assert!(!m.is_seen());
    }

    #[test]
    fn plans_caps_and_batches() {
        const MB: u64 = 1024 * 1024;
        let sizes = [
            (1, 10 * MB),
            (2, 26 * MB),
            (3, 20 * MB),
            (4, 5 * MB),
            (5, 25 * MB),
        ];
        let plan = plan_fetch(&[1, 2, 3, 4, 5, 6], &sizes);
        // 2 is over 25 MB, 6 has no size; batches stay within 32 MB.
        assert_eq!(plan.oversized, vec![2, 6]);
        assert_eq!(plan.full, vec![vec![1, 3], vec![4, 5]]);
        for b in &plan.full {
            let t: u64 = b
                .iter()
                .map(|u| sizes.iter().find(|s| s.0 == *u).unwrap().1)
                .sum();
            assert!(t <= MAX_CHUNK_BYTES);
        }
    }

    #[test]
    fn stub_keeps_headers() {
        let m = stub_message(
            b"Subject: big\r\nFrom: a@b.c\r\n\r\n",
            Some(30 * 1024 * 1024),
        );
        let t = String::from_utf8(m).unwrap();
        assert!(t.starts_with("Subject: big\r\nFrom: a@b.c\r\n\r\n[Message too large"));
        assert!(t.contains("30 MB"));
    }

    #[test]
    fn decodes_flags_only_fetch_and_rejects_incomplete() {
        let m =
            parse_one(b"* 3 FETCH (UID 9 FLAGS () X-GM-MSGID 2 X-GM-THRID 1 X-GM-LABELS ())\r\n")
                .unwrap();
        assert!(!m.is_seen() && m.labels.is_empty() && m.raw.is_none());
        // No X-GM-THRID → not usable.
        assert!(parse_one(b"* 3 FETCH (UID 9 FLAGS (\\Seen))\r\n").is_none());
        assert!(parse_one(b"* 5 EXISTS\r\n").is_none());
    }

    #[test]
    fn dates() {
        assert_eq!(parse_internal_date(" 1-Jan-1970 00:00:00 +0000"), Some(0));
        assert_eq!(parse_internal_date("01-Jan-1970 01:00:00 +0100"), Some(0));
        assert_eq!(parse_internal_date("garbage"), None);
        assert_eq!(imap_date(0), "1-Jan-1970");
        assert_eq!(imap_date(1_764_460_800), "30-Nov-2025");
        assert_eq!(imap_date(951_782_400), "29-Feb-2000");
        assert_eq!(since_date(1_764_460_800, 1), "31-Oct-2025");
    }

    #[test]
    fn sets_and_quoting() {
        assert_eq!(uid_set(&[10, 9, 7, 1, 2, 3, 3]), "1:3,7,9:10");
        assert_eq!(uid_set(&[5]), "5");
        let many: Vec<u32> = (0..1200).map(|i| i * 2).collect();
        let sets = uid_sets(&many);
        assert_eq!(sets.len(), 3);
        assert!(sets[0].starts_with("0,2,") && sets[2].ends_with(",2398"));
        assert_eq!(
            label_list(&["\\Inbox".into(), "c/feed".into(), "a\"b".into()]),
            r#"(\Inbox "c/feed" "a\"b")"#
        );
        assert_eq!(
            label_list(&["Gesch\u{e4}ft".into(), "R&D".into()]),
            r#"("Gesch&AOQ-ft" "R&-D")"#
        );
        assert_eq!(quote(r"a\b"), r#""a\\b""#);
    }
}
