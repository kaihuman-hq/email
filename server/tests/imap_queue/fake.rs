//! Fake Gmail IMAP server for integration tests: plain-text IMAP4rev1 on 127.0.0.1, just
//! enough for async-imap 0.12 and the sync worker (`imap/sync.rs`, `imap/client.rs`).
//!
//! Model: one message store; each message has a UID (shared by every mailbox), Gmail ids,
//! X-GM-LABELS, FLAGS and a MODSEQ. Mailboxes are label views: `[Gmail]/All Mail` = all but
//! `\Spam` / `\Trash`, `INBOX` = `\Inbox`, `[Gmail]/Sent Mail` = `\Sent`, `[Gmail]/Spam` =
//! `\Spam`, `[Gmail]/Trash` = `\Trash`. `SEARCH SINCE` / `X-GM-RAW` match everything.
//!
//! Faults: [`Fake::reject_store_matching`], [`Fake::go_silent`] (no FIN, no answers),
//! [`Fake::silent_on`] (go silent at the next command containing a text: LOGIN, STORE,
//! FETCH ...), [`Fake::drop_all`] (close sockets), [`Fake::freeze`] (silent and no longer
//! accepting, so a fresh fake can bind the same port: a frozen process).
//! New connections after a fault behave normally.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

pub const ALL_MAIL: &str = "[Gmail]/All Mail";
pub const SENT: &str = "[Gmail]/Sent Mail";
pub const SPAM: &str = "[Gmail]/Spam";
pub const TRASH: &str = "[Gmail]/Trash";
pub const DRAFTS: &str = "[Gmail]/Drafts";
const INTERNAL_DATE: &str = "01-Dec-2026 10:00:00 +0000";

/// One stored message.
#[derive(Debug, Clone)]
pub struct Msg {
    pub uid: u32,
    pub gm_msgid: u64,
    pub gm_thrid: u64,
    /// IMAP string values, e.g. `\Inbox`, `c/feed` (modified UTF-7 as on the wire).
    pub labels: Vec<String>,
    pub flags: Vec<String>,
    pub modseq: u64,
    pub raw: Vec<u8>,
}

#[derive(Debug, Default)]
struct State {
    msgs: Vec<Msg>,
    labels: Vec<String>,
    modseq: u64,
    commands: Vec<String>,
    stores: Vec<String>,
    logins: Vec<String>,
    connections: usize,
    /// Connections with an id below this stop answering.
    silent_below: usize,
    reject_store: Option<String>,
    /// A `UID FETCH <set> ...` with exactly this set answers `NO` while set.
    reject_fetch_set: Option<String>,
    reject_search: Option<String>,
    /// RENAME / DELETE answer `NO [CANNOT]` while set.
    reject_label_cmds: bool,
    /// Upper-case text: the next command containing it gets no answer, and every current
    /// connection goes silent (one-shot).
    silent_on: Option<String>,
}

/// Handle to a running fake server (cheap to clone).
#[derive(Clone)]
pub struct Fake {
    addr: SocketAddr,
    state: Arc<Mutex<State>>,
    /// Connections with an id below the value close.
    drop_below: Arc<watch::Sender<usize>>,
    /// Bumped by [`Fake::push_exists`].
    exists: Arc<watch::Sender<u64>>,
    /// The accept loop ([`Fake::freeze`] aborts it, closing the listener).
    accept: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

impl Fake {
    /// Bind 127.0.0.1:0 and serve until the runtime ends.
    pub async fn start() -> Fake {
        Fake::start_on(0).await
    }

    /// Bind 127.0.0.1:`port` (0 = any) and serve until the runtime ends or [`Fake::freeze`].
    pub async fn start_on(port: u16) -> Fake {
        let listener = TcpListener::bind(("127.0.0.1", port)).await.expect("bind");
        let fake = Fake {
            addr: listener.local_addr().expect("addr"),
            state: Arc::default(),
            drop_below: Arc::new(watch::channel(0).0),
            exists: Arc::new(watch::channel(0).0),
            accept: Arc::default(),
        };
        let f = fake.clone();
        let task = tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                let id = {
                    let mut st = f.lock();
                    st.connections += 1;
                    st.connections - 1
                };
                let f = f.clone();
                tokio::spawn(async move { f.serve(sock, id).await });
            }
        });
        *fake.accept.lock().unwrap_or_else(|e| e.into_inner()) = Some(task);
        fake
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Store a message (replaces one with the same UID). `labels` as IMAP strings.
    pub fn add_message(&self, uid: u32, gm_msgid: u64, gm_thrid: u64, labels: &[&str], raw: &[u8]) {
        let mut st = self.lock();
        st.modseq += 1;
        let m = Msg {
            uid,
            gm_msgid,
            gm_thrid,
            labels: labels.iter().map(|s| s.to_string()).collect(),
            flags: Vec::new(),
            modseq: st.modseq,
            raw: raw.to_vec(),
        };
        st.msgs.retain(|x| x.uid != uid);
        st.msgs.push(m);
        st.msgs.sort_by_key(|m| m.uid);
    }

    /// Remove a message (gone from Gmail).
    pub fn remove_message(&self, uid: u32) {
        self.lock().msgs.retain(|m| m.uid != uid);
    }

    /// Snapshot of a stored message.
    pub fn message(&self, uid: u32) -> Option<Msg> {
        self.lock().msgs.iter().find(|m| m.uid == uid).cloned()
    }

    /// Labels created with CREATE.
    /// Every stored message.
    pub fn messages(&self) -> Vec<Msg> {
        self.lock().msgs.clone()
    }

    pub fn created_labels(&self) -> Vec<String> {
        self.lock().labels.clone()
    }

    /// Raw `UID STORE ...` lines (tag stripped), in arrival order.
    pub fn stores(&self) -> Vec<String> {
        self.lock().stores.clone()
    }

    /// Every command line (tag stripped; LOGIN password redacted), in arrival order.
    pub fn commands(&self) -> Vec<String> {
        self.lock().commands.clone()
    }

    /// Accepted TCP connections so far.
    pub fn connections(&self) -> usize {
        self.lock().connections
    }

    /// Usernames of LOGIN commands.
    pub fn logins(&self) -> Vec<String> {
        self.lock().logins.clone()
    }

    /// A UID STORE whose line contains `text` gets `NO [CANNOT] rejected`; `None` clears.
    pub fn reject_store_matching(&self, text: Option<String>) {
        self.lock().reject_store = text;
    }

    /// A `UID FETCH <set> ...` for exactly `set` gets `NO [CANNOT] rejected`; `None` clears.
    pub fn reject_fetch_matching(&self, set: Option<String>) {
        self.lock().reject_fetch_set = set;
    }

    /// A `UID SEARCH` whose arguments equal `text` (case-insensitive) gets `NO`; `None` clears.
    pub fn reject_search_matching(&self, text: Option<String>) {
        self.lock().reject_search = text;
    }

    /// Mailbox-level label commands (RENAME, DELETE) answer `NO [CANNOT] busy` while `on`.
    pub fn reject_label_commands(&self, on: bool) {
        self.lock().reject_label_cmds = on;
    }

    /// A label that exists in Gmail without any message (as after a CREATE).
    pub fn create_label(&self, name: &str) {
        let mut st = self.lock();
        if !st.labels.iter().any(|l| l == name) {
            st.labels.push(name.to_string());
        }
    }

    /// Current connections stop answering (socket stays open, no FIN).
    pub fn go_silent(&self) {
        let mut st = self.lock();
        st.silent_below = st.connections;
    }

    /// The next command whose line contains `text` (case-insensitive; LOGIN lines read
    /// `LOGIN "user" ***`) gets no answer: that connection and every other current one go
    /// silent (no FIN). One-shot: later connections answer normally.
    pub fn silent_on(&self, text: &str) {
        self.lock().silent_on = Some(text.to_ascii_uppercase());
    }

    /// Like a `kill -STOP` of the server process: current connections stop answering (no FIN)
    /// and the listener is closed, so a new fake can bind the same port.
    pub async fn freeze(&self) {
        self.go_silent();
        let task = self.accept.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(t) = task {
            t.abort();
            let _ = t.await;
        }
    }

    /// Close every current connection.
    pub fn drop_all(&self) {
        let n = self.lock().connections;
        self.drop_below.send_replace(n);
    }

    /// Send `* n EXISTS` to clients that are idling.
    pub fn push_exists(&self) {
        self.exists.send_modify(|v| *v += 1);
    }

    async fn serve(self, sock: TcpStream, id: usize) {
        let mut drop_rx = self.drop_below.subscribe();
        let (r, w) = sock.into_split();
        let mut conn = Conn {
            fake: self.clone(),
            id,
            r: BufReader::new(r),
            w,
            selected: None,
        };
        if *drop_rx.borrow() > id {
            return;
        }
        // Drop first: a woken task must not answer a command after `drop_all`.
        tokio::select! {
            biased;
            _ = drop_rx.wait_for(|n| *n > id) => {}
            _ = conn.run() => {}
        }
    }
}

struct Conn {
    fake: Fake,
    id: usize,
    r: BufReader<OwnedReadHalf>,
    w: OwnedWriteHalf,
    selected: Option<String>,
}

/// Messages visible in `mailbox`.
fn in_mailbox(m: &Msg, mailbox: &str) -> bool {
    let has = |l: &str| m.labels.iter().any(|x| x.eq_ignore_ascii_case(l));
    match mailbox {
        ALL_MAIL => !has("\\Spam") && !has("\\Trash"),
        SENT => has("\\Sent"),
        SPAM => has("\\Spam"),
        TRASH => has("\\Trash"),
        DRAFTS => has("\\Draft"),
        m if m.eq_ignore_ascii_case("INBOX") => has("\\Inbox"),
        other => has(other),
    }
}

impl Conn {
    fn silent(&self) -> bool {
        self.id < self.fake.lock().silent_below
    }

    async fn send(&mut self, text: &str) -> std::io::Result<()> {
        self.send_bytes(text.as_bytes()).await
    }

    async fn send_bytes(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        if self.silent() {
            return Ok(());
        }
        self.w.write_all(bytes).await?;
        self.w.flush().await
    }

    /// One command, with synchronizing literals (`{n}`) inlined.
    async fn read_command(&mut self) -> std::io::Result<Option<Vec<u8>>> {
        let mut out = Vec::new();
        loop {
            let mut line = Vec::new();
            if self.r.read_until(b'\n', &mut line).await? == 0 {
                return Ok(None);
            }
            while matches!(line.last(), Some(b'\r' | b'\n')) {
                line.pop();
            }
            let lit = literal_len(&line);
            out.extend_from_slice(&line);
            let Some(n) = lit else { return Ok(Some(out)) };
            // `{n+}` (LITERAL+ / LITERAL-) gets no continuation.
            if !line.ends_with(b"+}") {
                self.send("+ Ready for literal\r\n").await?;
            }
            let mut buf = vec![0u8; n];
            self.r.read_exact(&mut buf).await?;
            out.extend_from_slice(b"\r\n");
            out.extend_from_slice(&buf);
        }
    }

    async fn run(&mut self) -> std::io::Result<()> {
        self.send("* OK [CAPABILITY IMAP4rev1 IDLE CONDSTORE X-GM-EXT-1 UIDPLUS MOVE] Fake Gmail ready\r\n")
            .await?;
        while let Some(raw) = self.read_command().await? {
            let line = String::from_utf8_lossy(&raw).into_owned();
            let (tag, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
            let (tag, rest) = (tag.to_string(), rest.to_string());
            let upper = rest.to_ascii_uppercase();
            {
                let mut st = self.fake.lock();
                let logged = if upper.starts_with("LOGIN ") {
                    let user = unquote_first(&rest[6..]);
                    st.logins.push(user.clone());
                    format!("LOGIN {} ***", quote(&user))
                } else {
                    rest.lines().next().unwrap_or("").to_string()
                };
                if st
                    .silent_on
                    .as_ref()
                    .is_some_and(|t| logged.to_ascii_uppercase().contains(t.as_str()))
                {
                    st.silent_on = None;
                    st.silent_below = st.connections;
                }
                st.commands.push(logged);
                if upper.starts_with("UID STORE ") {
                    st.stores.push(rest.clone());
                }
            }
            if self.silent() {
                continue;
            }
            let word = upper.split_whitespace().next().unwrap_or("").to_string();
            match word.as_str() {
                "CAPABILITY" => {
                    self.send("* CAPABILITY IMAP4rev1 IDLE CONDSTORE X-GM-EXT-1 UIDPLUS MOVE\r\n")
                        .await?;
                    self.ok(&tag, "CAPABILITY completed").await?;
                }
                "LOGIN" => self.ok(&tag, "LOGIN completed").await?,
                "NOOP" => self.ok(&tag, "NOOP completed").await?,
                "LOGOUT" => {
                    self.send("* BYE logging out\r\n").await?;
                    self.ok(&tag, "LOGOUT completed").await?;
                    return Ok(());
                }
                "LIST" => self.list(&tag).await?,
                "SELECT" | "EXAMINE" => self.select(&tag, &rest).await?,
                "CREATE" => self.create(&tag, &rest).await?,
                "RENAME" => self.rename(&tag, &rest).await?,
                "DELETE" => self.delete(&tag, &rest).await?,
                "IDLE" => {
                    if !self.idle(&tag).await? {
                        return Ok(());
                    }
                }
                "APPEND" => self.append(&tag, &raw).await?,
                "UID" => self.uid(&tag, &rest).await?,
                _ => self.send(&format!("{tag} BAD unknown command\r\n")).await?,
            }
        }
        Ok(())
    }

    async fn ok(&mut self, tag: &str, text: &str) -> std::io::Result<()> {
        self.send(&format!("{tag} OK {text}\r\n")).await
    }

    async fn list(&mut self, tag: &str) -> std::io::Result<()> {
        let mut out = String::from("* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n");
        out.push_str("* LIST (\\HasChildren \\Noselect) \"/\" \"[Gmail]\"\r\n");
        for (attr, name) in [
            ("\\All", ALL_MAIL),
            ("\\Sent", SENT),
            ("\\Junk", SPAM),
            ("\\Trash", TRASH),
        ] {
            out.push_str(&format!(
                "* LIST (\\HasNoChildren {attr}) \"/\" {}\r\n",
                quote(name)
            ));
        }
        for l in self.fake.lock().labels.clone() {
            out.push_str(&format!("* LIST (\\HasNoChildren) \"/\" {}\r\n", quote(&l)));
        }
        self.send(&out).await?;
        self.ok(tag, "LIST completed").await
    }

    async fn select(&mut self, tag: &str, rest: &str) -> std::io::Result<()> {
        let args = &rest[rest.find(' ').map_or(rest.len(), |i| i + 1)..];
        let name = unquote_first(args);
        let (exists, uidnext, modseq) = {
            let st = self.fake.lock();
            let n = st.msgs.iter().filter(|m| in_mailbox(m, &name)).count();
            let next = st.msgs.iter().map(|m| m.uid).max().unwrap_or(0) + 1;
            (n, next, st.modseq.max(1))
        };
        self.selected = Some(name);
        let mode = if rest.to_ascii_uppercase().starts_with("EXAMINE") {
            "READ-ONLY"
        } else {
            "READ-WRITE"
        };
        self.send(&format!(
            "* FLAGS (\\Answered \\Flagged \\Draft \\Deleted \\Seen)\r\n\
             * OK [PERMANENTFLAGS (\\Answered \\Flagged \\Draft \\Deleted \\Seen \\*)] Flags permitted.\r\n\
             * OK [UIDVALIDITY 1] UIDs valid.\r\n\
             * {exists} EXISTS\r\n\
             * 0 RECENT\r\n\
             * OK [UIDNEXT {uidnext}] Predicted next UID.\r\n\
             * OK [HIGHESTMODSEQ {modseq}]\r\n\
             {tag} OK [{mode}] selected\r\n"
        ))
        .await
    }

    async fn create(&mut self, tag: &str, rest: &str) -> std::io::Result<()> {
        let name = unquote_first(&rest[7.min(rest.len())..]);
        let exists = {
            let mut st = self.fake.lock();
            let known = st.labels.contains(&name)
                || [ALL_MAIL, SENT, SPAM, TRASH, "INBOX"].contains(&name.as_str());
            if !known {
                st.labels.push(name);
            }
            known
        };
        if exists {
            self.send(&format!(
                "{tag} NO [ALREADYEXISTS] Duplicate folder name\r\n"
            ))
            .await
        } else {
            self.ok(tag, "CREATE completed").await
        }
    }

    /// `RENAME from to`: relabels every message (Gmail). NO [NONEXISTENT] when `from` is
    /// unknown, NO [ALREADYEXISTS] when `to` exists (created or on a message).
    async fn rename(&mut self, tag: &str, rest: &str) -> std::io::Result<()> {
        if self.fake.lock().reject_label_cmds {
            return self.send(&format!("{tag} NO [CANNOT] busy\r\n")).await;
        }
        let names = tokens(&rest[7.min(rest.len())..]);
        let (from, to) = (
            names.first().cloned().unwrap_or_default(),
            names.get(1).cloned().unwrap_or_default(),
        );
        let verdict = {
            let mut st = self.fake.lock();
            let has = |st: &State, n: &str| {
                st.labels.iter().any(|l| l.eq_ignore_ascii_case(n))
                    || st
                        .msgs
                        .iter()
                        .any(|m| m.labels.iter().any(|l| l.eq_ignore_ascii_case(n)))
            };
            if !has(&st, &from) {
                "NO [NONEXISTENT] no such label"
            } else if has(&st, &to) && !from.eq_ignore_ascii_case(&to) {
                "NO [ALREADYEXISTS] Duplicate folder name"
            } else {
                st.modseq += 1;
                let modseq = st.modseq;
                st.labels.retain(|l| !l.eq_ignore_ascii_case(&from));
                st.labels.push(to.clone());
                for m in st.msgs.iter_mut() {
                    if let Some(l) = m.labels.iter_mut().find(|l| l.eq_ignore_ascii_case(&from)) {
                        *l = to.clone();
                        m.modseq = modseq;
                    }
                }
                "OK RENAME completed"
            }
        };
        self.send(&format!("{tag} {verdict}\r\n")).await
    }

    /// `DELETE label`: drops it from every message and the created list; NO when unknown.
    async fn delete(&mut self, tag: &str, rest: &str) -> std::io::Result<()> {
        if self.fake.lock().reject_label_cmds {
            return self.send(&format!("{tag} NO [CANNOT] busy\r\n")).await;
        }
        let name = unquote_first(&rest[7.min(rest.len())..]);
        let known = {
            let mut st = self.fake.lock();
            let known = st.labels.iter().any(|l| l.eq_ignore_ascii_case(&name))
                || st
                    .msgs
                    .iter()
                    .any(|m| m.labels.iter().any(|l| l.eq_ignore_ascii_case(&name)));
            if known {
                st.modseq += 1;
                let modseq = st.modseq;
                st.labels.retain(|l| !l.eq_ignore_ascii_case(&name));
                for m in st.msgs.iter_mut() {
                    let before = m.labels.len();
                    m.labels.retain(|l| !l.eq_ignore_ascii_case(&name));
                    if m.labels.len() != before {
                        m.modseq = modseq;
                    }
                }
            }
            known
        };
        if known {
            self.ok(tag, "DELETE completed").await
        } else {
            self.send(&format!("{tag} NO [NONEXISTENT] no such label\r\n"))
                .await
        }
    }

    /// `false` when the connection ended during IDLE.
    async fn idle(&mut self, tag: &str) -> std::io::Result<bool> {
        self.send("+ idling\r\n").await?;
        let mut exists = self.fake.exists.subscribe();
        exists.mark_unchanged();
        loop {
            let mut line = Vec::new();
            tokio::select! {
                n = self.r.read_until(b'\n', &mut line) => {
                    if n? == 0 {
                        return Ok(false);
                    }
                    let text = String::from_utf8_lossy(&line);
                    self.fake.lock().commands.push(text.trim_end().to_string());
                    if text.trim().eq_ignore_ascii_case("DONE") {
                        self.ok(tag, "IDLE terminated").await?;
                        return Ok(true);
                    }
                }
                changed = exists.changed() => {
                    if changed.is_err() {
                        return Ok(false);
                    }
                    let n = {
                        let st = self.fake.lock();
                        let mb = self.selected.clone().unwrap_or_else(|| ALL_MAIL.into());
                        st.msgs.iter().filter(|m| in_mailbox(m, &mb)).count()
                    };
                    self.send(&format!("* {n} EXISTS\r\n")).await?;
                }
            }
        }
    }

    async fn append(&mut self, tag: &str, raw: &[u8]) -> std::io::Result<()> {
        let head_end = raw
            .windows(2)
            .position(|w| w == b"\r\n")
            .unwrap_or(raw.len());
        let head = String::from_utf8_lossy(&raw[..head_end]).into_owned();
        let body = raw.get(head_end + 2..).unwrap_or_default().to_vec();
        let args = head.split_once(' ').map_or("", |(_, a)| a);
        let args = args.strip_prefix("APPEND ").unwrap_or(args);
        let mailbox = unquote_first(args);
        let uid = {
            let mut st = self.fake.lock();
            let uid = st.msgs.iter().map(|m| m.uid).max().unwrap_or(0) + 1;
            st.modseq += 1;
            let mut labels = Vec::new();
            if mailbox == SENT {
                labels.push("\\Sent".to_string());
            } else if mailbox == DRAFTS {
                labels.push("\\Draft".to_string());
            } else if mailbox.eq_ignore_ascii_case("INBOX") {
                labels.push("\\Inbox".to_string());
            }
            let flags = if head.contains("\\Seen") {
                vec!["\\Seen".to_string()]
            } else {
                Vec::new()
            };
            let m = Msg {
                uid,
                gm_msgid: 9_000_000 + u64::from(uid),
                gm_thrid: 9_000_000 + u64::from(uid),
                labels,
                flags,
                modseq: st.modseq,
                raw: body,
            };
            st.msgs.push(m);
            uid
        };
        self.ok(tag, &format!("[APPENDUID 1 {uid}] APPEND completed"))
            .await
    }

    async fn uid(&mut self, tag: &str, rest: &str) -> std::io::Result<()> {
        let args = rest[3..].trim_start();
        let (cmd, args) = args.split_once(' ').unwrap_or((args, ""));
        match cmd.to_ascii_uppercase().as_str() {
            "SEARCH" => self.search(tag, args).await,
            "FETCH" => self.fetch(tag, args).await,
            "STORE" => self.store(tag, args).await,
            "MOVE" => self.mv(tag, args).await,
            _ => {
                self.send(&format!("{tag} BAD unknown UID command\r\n"))
                    .await
            }
        }
    }

    fn visible(&self) -> Vec<Msg> {
        let mb = self.selected.clone().unwrap_or_else(|| ALL_MAIL.into());
        self.fake
            .lock()
            .msgs
            .iter()
            .filter(|m| in_mailbox(m, &mb))
            .cloned()
            .collect()
    }

    async fn search(&mut self, tag: &str, args: &str) -> std::io::Result<()> {
        let upper = args.to_ascii_uppercase();
        let refused = self.fake.lock().reject_search.clone();
        if refused.is_some_and(|r| r.eq_ignore_ascii_case(args.trim())) {
            return self
                .send(&format!("{tag} NO [UNAVAILABLE] search refused\r\n"))
                .await;
        }
        let msgs = self.visible();
        let hits: Vec<u32> = if let Some(set) = upper.strip_prefix("UID ") {
            let max = msgs.iter().map(|m| m.uid).max().unwrap_or(0);
            let set = set.split_whitespace().next().unwrap_or("");
            let mut v: Vec<u32> = msgs
                .iter()
                .map(|m| m.uid)
                .filter(|u| in_set(set, *u, max))
                .collect();
            // RFC 3501: `n:*` with n > max still matches the highest UID.
            if v.is_empty() && set.ends_with(":*") && max > 0 {
                v.push(max);
            }
            v
        } else if upper.starts_with("HEADER MESSAGE-ID ") {
            let id = unquote_first(&args[18..]);
            let want_sent = upper.contains("X-GM-LABELS \\SENT");
            let want_draft = upper.trim_end().ends_with(" DRAFT");
            msgs.iter()
                .filter(|m| {
                    let hdr = String::from_utf8_lossy(&m.raw).to_ascii_lowercase();
                    hdr.contains(&id.to_ascii_lowercase())
                        && (!want_sent || m.labels.iter().any(|l| l == "\\Sent"))
                        && (!want_draft || m.flags.iter().chain(&m.labels).any(|l| l == "\\Draft"))
                })
                .map(|m| m.uid)
                .collect()
        } else if upper.starts_with("X-GM-LABELS ") {
            let want = unquote_first(&args[12..]);
            msgs.iter()
                .filter(|m| m.labels.iter().any(|l| l.eq_ignore_ascii_case(&want)))
                .map(|m| m.uid)
                .collect()
        } else if upper.trim() == "DRAFT" {
            msgs.iter()
                .filter(|m| m.flags.iter().chain(&m.labels).any(|l| l == "\\Draft"))
                .map(|m| m.uid)
                .collect()
        } else {
            // ALL, SINCE <date>, X-GM-RAW "<q>": everything.
            msgs.iter().map(|m| m.uid).collect()
        };
        let list: Vec<String> = hits.iter().map(u32::to_string).collect();
        let sep = if list.is_empty() { "" } else { " " };
        self.send(&format!("* SEARCH{sep}{}\r\n", list.join(" ")))
            .await?;
        self.ok(tag, "SEARCH completed").await
    }

    async fn fetch(&mut self, tag: &str, args: &str) -> std::io::Result<()> {
        let (set, items) = args.split_once(' ').unwrap_or((args, ""));
        if self.fake.lock().reject_fetch_set.as_deref() == Some(set) {
            return self.send(&format!("{tag} NO [CANNOT] rejected\r\n")).await;
        }
        let up = items.to_ascii_uppercase();
        let changed_since: Option<u64> = up
            .split("CHANGEDSINCE ")
            .nth(1)
            .and_then(|s| s.trim_end_matches(')').trim().split(')').next())
            .and_then(|s| s.trim().parse().ok());
        let want_modseq = up.contains("MODSEQ") || changed_since.is_some();
        let msgs = self.visible();
        let max = msgs.iter().map(|m| m.uid).max().unwrap_or(0);
        let mut out = Vec::new();
        for (i, m) in msgs.iter().enumerate() {
            if !in_set(set, m.uid, max) || changed_since.is_some_and(|c| m.modseq <= c) {
                continue;
            }
            let mut attrs = format!(
                "UID {} X-GM-MSGID {} X-GM-THRID {} X-GM-LABELS ({}) FLAGS ({})",
                m.uid,
                m.gm_msgid,
                m.gm_thrid,
                label_list(&m.labels),
                m.flags.join(" ")
            );
            if up.contains("INTERNALDATE") {
                attrs.push_str(&format!(" INTERNALDATE \"{INTERNAL_DATE}\""));
            }
            if up.contains("RFC822.SIZE") {
                attrs.push_str(&format!(" RFC822.SIZE {}", m.raw.len()));
            }
            if want_modseq {
                attrs.push_str(&format!(" MODSEQ ({})", m.modseq));
            }
            out.extend_from_slice(format!("* {} FETCH ({attrs}", i + 1).as_bytes());
            let body = if up.contains("BODY.PEEK[HEADER]") || up.contains("BODY[HEADER]") {
                let end = m
                    .raw
                    .windows(4)
                    .position(|w| w == b"\r\n\r\n")
                    .map_or(m.raw.len(), |p| p + 4);
                Some(("BODY[HEADER]<0>", &m.raw[..end]))
            } else if up.contains("BODY.PEEK[]") || up.contains("BODY[]") {
                Some(("BODY[]", &m.raw[..]))
            } else {
                None
            };
            if let Some((name, bytes)) = body {
                out.extend_from_slice(format!(" {name} {{{}}}\r\n", bytes.len()).as_bytes());
                out.extend_from_slice(bytes);
            }
            out.extend_from_slice(b")\r\n");
        }
        out.extend_from_slice(format!("{tag} OK FETCH completed\r\n").as_bytes());
        self.send_bytes(&out).await
    }

    async fn store(&mut self, tag: &str, args: &str) -> std::io::Result<()> {
        let line = format!("UID STORE {args}");
        let reject = self.fake.lock().reject_store.clone();
        if reject.is_some_and(|t| line.contains(&t)) {
            return self.send(&format!("{tag} NO [CANNOT] rejected\r\n")).await;
        }
        let mut parts = args.splitn(3, ' ');
        let (set, op, list) = (
            parts.next().unwrap_or(""),
            parts.next().unwrap_or("").to_ascii_uppercase(),
            parts.next().unwrap_or(""),
        );
        let values = parse_list(list);
        let (add, item) = match op.chars().next() {
            Some('+') => (Some(true), &op[1..]),
            Some('-') => (Some(false), &op[1..]),
            _ => (None, op.as_str()),
        };
        let labels = item.starts_with("X-GM-LABELS");
        let silent = item.ends_with(".SILENT");
        let mut out = String::new();
        {
            let mut st = self.fake.lock();
            st.modseq += 1;
            let modseq = st.modseq;
            let mb = self.selected.clone().unwrap_or_else(|| ALL_MAIL.into());
            let max = st.msgs.iter().map(|m| m.uid).max().unwrap_or(0);
            let mut seq = 0;
            for m in st.msgs.iter_mut() {
                if !in_mailbox(m, &mb) {
                    continue;
                }
                seq += 1;
                if !in_set(set, m.uid, max) {
                    continue;
                }
                let target = if labels { &mut m.labels } else { &mut m.flags };
                match add {
                    Some(true) => {
                        for v in &values {
                            if !target.iter().any(|x| x.eq_ignore_ascii_case(v)) {
                                target.push(v.clone());
                            }
                        }
                    }
                    Some(false) => {
                        target.retain(|x| !values.iter().any(|v| v.eq_ignore_ascii_case(x)))
                    }
                    None => *target = values.clone(),
                }
                m.modseq = modseq;
                if !silent {
                    if labels {
                        out.push_str(&format!(
                            "* {seq} FETCH (X-GM-LABELS ({}) UID {})\r\n",
                            label_list(&m.labels),
                            m.uid
                        ));
                    } else {
                        out.push_str(&format!(
                            "* {seq} FETCH (FLAGS ({}) UID {})\r\n",
                            m.flags.join(" "),
                            m.uid
                        ));
                    }
                }
            }
        }
        out.push_str(&format!("{tag} OK STORE completed\r\n"));
        self.send(&out).await
    }

    async fn mv(&mut self, tag: &str, args: &str) -> std::io::Result<()> {
        let (set, target) = args.split_once(' ').unwrap_or((args, ""));
        let target = unquote_first(target);
        {
            let mut st = self.fake.lock();
            st.modseq += 1;
            let modseq = st.modseq;
            let mb = self.selected.clone().unwrap_or_else(|| ALL_MAIL.into());
            let max = st.msgs.iter().map(|m| m.uid).max().unwrap_or(0);
            for m in st.msgs.iter_mut() {
                if !in_mailbox(m, &mb) || !in_set(set, m.uid, max) {
                    continue;
                }
                m.labels.retain(|l| l != "\\Spam" && l != "\\Trash");
                match target.as_str() {
                    SPAM => m.labels.push("\\Spam".into()),
                    TRASH => m.labels.push("\\Trash".into()),
                    t if t.eq_ignore_ascii_case("INBOX")
                        && !m.labels.iter().any(|l| l == "\\Inbox") =>
                    {
                        m.labels.push("\\Inbox".into());
                    }
                    _ => {}
                }
                m.modseq = modseq;
            }
        }
        self.ok(tag, "MOVE completed").await
    }
}

/// `{n}` at the end of a command line.
fn literal_len(line: &[u8]) -> Option<usize> {
    let s = std::str::from_utf8(line).ok()?;
    let inner = s.strip_suffix('}')?;
    let start = inner.rfind('{')?;
    inner[start + 1..].trim_end_matches('+').parse().ok()
}

/// Does `set` (`1`, `1:5`, `7:*`, `1,3:4`) contain `uid`? `*` = `max`.
fn in_set(set: &str, uid: u32, max: u32) -> bool {
    let num = |s: &str| {
        if s == "*" {
            Some(max)
        } else {
            s.parse::<u32>().ok()
        }
    };
    set.split(',').any(|part| match part.split_once(':') {
        Some((a, b)) => match (num(a), num(b)) {
            (Some(a), Some(b)) => (a.min(b)..=a.max(b)).contains(&uid),
            _ => false,
        },
        None => num(part) == Some(uid),
    })
}

/// IMAP quoted string.
fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Labels on the wire: `\System` bare, others quoted.
fn label_list(labels: &[String]) -> String {
    labels
        .iter()
        .map(|l| {
            if l.starts_with('\\') && l[1..].chars().all(|c| c.is_ascii_alphanumeric()) {
                l.clone()
            } else {
                quote(l)
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Tokens of an IMAP list or argument string: atoms and quoted strings (unescaped).
fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            ' ' | '(' | ')' => {
                chars.next();
            }
            '"' => {
                chars.next();
                let mut t = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => {
                            if let Some(n) = chars.next() {
                                t.push(n);
                            }
                        }
                        '"' => break,
                        c => t.push(c),
                    }
                }
                out.push(t);
            }
            _ => {
                let mut t = String::new();
                while let Some(&c) = chars.peek() {
                    if matches!(c, ' ' | '(' | ')') {
                        break;
                    }
                    t.push(c);
                    chars.next();
                }
                out.push(t);
            }
        }
    }
    out
}

fn parse_list(s: &str) -> Vec<String> {
    tokens(s)
}

/// First argument (quoted or atom), unescaped.
fn unquote_first(s: &str) -> String {
    tokens(s).into_iter().next().unwrap_or_default()
}
