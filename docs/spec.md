# Engineering Specification: Minimal Personal Web Email Client

## 1. Executive Summary & Goals

This document specifies a lightweight, self-hosted, single-binary personal web email client built in **Rust** with an **HTMX + SolidJS islands** frontend and **SQLite (FTS5)** storage.

### Core Objectives
1. **Replace Gmail's Retiring "Send as" Feature:** Continue using Gmail as a free, high-reliability mail store and spam filter (with inbound custom-domain mail forwarded via Cloudflare Email Routing), while sending custom-domain replies through external transactional providers (**Cloudflare Email Service**, **Resend**, or **AWS SES**) and preserving Gmail thread integrity.
2. **Zero OAuth Maintenance for Mail:** Use **Gmail IMAP + App Password** with Google's native IMAP extensions (`X-GM-THRID`, `X-GM-MSGID`, `X-GM-LABELS`, `X-GM-RAW`) instead of the Gmail REST API to avoid Google Cloud's 7-day Testing-mode OAuth token expiration and CASA verification overhead.
3. **Calm, HEY-Inspired Workflow:** Organize mail into opinionated containers (`screener`, `needs-answer`, `waiting`, `feed`, `paper-trail`, `done`) backed 1:1 by Gmail labels (`c/*`), with spy-pixel stripping and keyboard-first navigation.
4. **First-Class `kaihuman` Integration:** Treat email as an ingestion pipe into `kaihuman` via one-keystroke promotion and automated structured extraction.
5. **Minimal Footprint:** Compile backend, migrations, and frontend assets into a single Rust binary idling at ~15–30 MB RAM.

---

## 2. System Architecture & Data Flow

```text
[Custom Domains] ──(Cloudflare Email Routing)──▶ [Gmail (Storage & Spam Filter)]
                                                          ▲          │
                                             IMAP APPEND  │          │ IMAP IDLE / FETCH
                                             & X-GM-LABELS│          │ (App Password)
                                                          │          ▼
[Browser: HTMX + SolidJS] ◀──(HTTP + SSE)──▶ [Single-Binary Rust Server + SQLite FTS5]
                                                 │            │            │
                                                 ▼            ▼            ▼
                                       [EmailSender Trait]  [LLM API]  [kaihuman API]
                                       • Cloudflare Email
                                       • Resend
                                       • AWS SES (SMTP)
```

### Architectural Decisions
* **Gmail as Source of Truth:** All container assignments map 1:1 to prefixed Gmail labels (e.g., `c/needs-answer`, `c/waiting`). If the custom client is ever offline, the exact organizational state remains visible in Gmail.
* **Server-Side SQLite FTS5 over Browser IndexedDB:** Because the client uses HTMX + SolidJS islands talking to a low-latency local/Tailscale Rust server, keeping search and state in SQLite FTS5 avoids dual-state client/server sync bugs while delivering <10ms HTML fragment responses.
* **Outbox-First Sending:** Clicking "Send" writes a row to a local `outbox` table with a 10-second delay (`send_at = now + 10s`), enabling instant **Undo Send** and automatic retries on transient provider errors.

---

## 3. Technology Stack

### Backend (Rust)
| Responsibility | Crate | Notes |
| :--- | :--- | :--- |
| **Web Server & SSE** | `axum`, `tokio`, `tower-http` | Async HTTP, Server-Sent Events for real-time UI updates |
| **IMAP Client** | `async-imap` | Async TLS IMAP with raw command support for `X-GM-*` extensions |
| **MIME Parsing** | `mail-parser` | Zero-copy MIME parsing, HTML/text extraction, `.ics` detection |
| **MIME Building** | `mail-builder` | Builds canonical RFC 2822 bytes for SES SMTP and IMAP `APPEND` |
| **HTML Sanitizer** | `ammonia` | Strips `<script>`, unsafe attributes, and tracking pixels server-side |
| **HTTP Client** | `reqwest` | Calls Cloudflare Email API, Resend API, LLM APIs, and `kaihuman` |
| **SMTP Transport** | `lettre` | Async SMTP transport for AWS SES (avoids heavy AWS SDK compile times) |
| **Database** | `sqlx` or `rusqlite` | SQLite in WAL mode with FTS5 full-text search |
| **HTML Templating** | `maud` or `askama` | Compile-time HTML fragments for HTMX |
| **Asset Embedding** | `rust-embed` | Bundles compiled SolidJS islands and CSS into the single binary |

### Frontend (Minimal Footprint)
* **HTMX:** Handles container switching, thread list/detail loading, archiving, labeling, and FTS5 search via HTML fragments.
* **SolidJS Islands:** Mounted *only* for high-interactivity components:
  1. `Cmd+K` command palette & global keyboard navigation (`j`/`k`, `e`, `r`, `k` for `kaihuman`).
  2. Markdown composer with identity selector (`From:`) and Undo Send toast.
  3. Inline `.ics` calendar invite RSVP card.
* **Styling:** Minimalist, terminal-inspired native CSS (using `@layer`, zero heavy CSS frameworks).

---

## 4. Configuration Specification (`config.toml`)

Secrets are referenced via environment variable names (`*_env`) rather than stored directly in `config.toml`.

```toml
[server]
bind = "127.0.0.1:8080"
base_url = "https://mail.internal.local"

[gmail]
imap_host = "imap.gmail.com"
imap_port = 993
username = "user@gmail.com"
app_password_env = "GMAIL_APP_PASSWORD"
sync_months_back = 12 # Initial backfill window; older mail queried via X-GM-RAW

[providers.cf]
type = "cloudflare"
account_id = "your-cf-account-id"
api_token_env = "CF_EMAIL_TOKEN"

[providers.resend]
type = "resend"
api_key_env = "RESEND_API_KEY"

[providers.ses]
type = "ses_smtp"
host = "email-smtp.eu-central-1.amazonaws.com"
port = 587
username_env = "SES_SMTP_USER"
password_env = "SES_SMTP_PASS"

[[identities]]
email = "you@domain-a.com"
name = "Your Name"
provider = "cf"
default = true

[[identities]]
email = "you@domain-b.com"
name = "Your Name"
provider = "resend"

[[identities]]
email = "you@domain-c.com"
name = "Your Name"
provider = "ses"

[ai]
enabled = true
provider = "openai_compatible"
base_url = "https://api.anthropic.com/v1" # or OpenAI / local endpoint
api_key_env = "AI_API_KEY"
triage_model = "fast-model-id"
draft_model = "quality-model-id"

[kaihuman]
enabled = true
webhook_url = "http://127.0.0.1:9000/api/ingest/email"
api_token_env = "KAIHUMAN_API_TOKEN"
```

---

## 5. Database Schema (`migrations/001_init.sql`)

Enable `PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL;` on connection startup.

```sql
-- 1. IMAP sync cursor for [Gmail]/All Mail
CREATE TABLE sync_state (
    mailbox TEXT PRIMARY KEY,
    uid_validity INTEGER NOT NULL,
    last_uid INTEGER NOT NULL DEFAULT 0,
    highest_modseq INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);

-- 2. Threads (keyed by Gmail's canonical 64-bit X-GM-THRID)
CREATE TABLE threads (
    gm_thrid INTEGER PRIMARY KEY,
    subject TEXT NOT NULL,
    snippet TEXT NOT NULL,
    last_message_at INTEGER NOT NULL,
    unread_count INTEGER NOT NULL DEFAULT 0,
    -- Maps 1:1 to Gmail labels: 'screener', 'needs-answer', 'waiting', 'feed', 'paper-trail', 'done'
    container TEXT NOT NULL DEFAULT 'screener',
    kaihuman_ref TEXT -- External ID / deep link once promoted to kaihuman
);

CREATE INDEX idx_threads_container_date ON threads(container, last_message_at DESC);

-- 3. Individual messages (keyed by X-GM-MSGID)
CREATE TABLE messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT, -- Rowid for FTS5 external content sync
    gm_msgid INTEGER NOT NULL UNIQUE,
    gm_thrid INTEGER NOT NULL REFERENCES threads(gm_thrid) ON DELETE CASCADE,
    imap_uid INTEGER NOT NULL,
    message_id_header TEXT NOT NULL,      -- RFC 5322 Message-ID (for In-Reply-To)
    in_reply_to TEXT,
    references_header TEXT,
    from_addr TEXT NOT NULL,
    from_name TEXT NOT NULL DEFAULT '',
    to_addrs TEXT NOT NULL,               -- JSON array of strings
    cc_addrs TEXT NOT NULL DEFAULT '[]',  -- JSON array of strings
    subject TEXT NOT NULL,
    body_text TEXT NOT NULL,
    body_html_clean TEXT,                 -- Pre-sanitized with ammonia (spy pixels stripped)
    labels_json TEXT NOT NULL DEFAULT '[]',
    is_read INTEGER NOT NULL DEFAULT 0,
    has_attachments INTEGER NOT NULL DEFAULT 0,
    has_ics INTEGER NOT NULL DEFAULT 0,
    received_at INTEGER NOT NULL
);

CREATE INDEX idx_messages_thread ON messages(gm_thrid, received_at ASC);

-- 4. Full-Text Search (external content table -> zero duplicate text storage)
CREATE VIRTUAL TABLE messages_fts USING fts5(
    from_name,
    from_addr,
    subject,
    body_text,
    content='messages',
    content_rowid='id',
    tokenize='porter unicode61'
);

CREATE TRIGGER messages_ai AFTER INSERT ON messages BEGIN
    INSERT INTO messages_fts(rowid, from_name, from_addr, subject, body_text)
    VALUES (new.id, new.from_name, new.from_addr, new.subject, new.body_text);
END;

CREATE TRIGGER messages_ad AFTER DELETE ON messages BEGIN
    INSERT INTO messages_fts(messages_fts, rowid, from_name, from_addr, subject, body_text)
    VALUES ('delete', old.id, old.from_name, old.from_addr, old.subject, old.body_text);
END;

-- 5. HEY-style Screener & Deterministic Routing Rules
CREATE TABLE sender_rules (
    pattern TEXT PRIMARY KEY, -- Exact email ('boss@co.com') or domain ('@substack.com')
    action TEXT NOT NULL,     -- 'allow' | 'block'
    target_container TEXT NOT NULL, -- 'needs-answer' | 'feed' | 'paper-trail' | 'done'
    created_at INTEGER NOT NULL
);

-- 6. Local Outbox (Undo Send + retry queue)
CREATE TABLE outbox (
    id TEXT PRIMARY KEY,      -- UUID v4
    from_identity TEXT NOT NULL,
    payload_json TEXT NOT NULL, -- Serialized OutgoingEmail
    send_at INTEGER NOT NULL, -- Unix timestamp (now + 10s for Undo Send)
    status TEXT NOT NULL DEFAULT 'queued', -- 'queued' | 'sending' | 'sent' | 'failed'
    attempts INTEGER NOT NULL DEFAULT 0,
    last_error TEXT
);
```

---

## 6. Rust Module Layout & Concurrency Model

```text
src/
├── main.rs              # Boots SQLite, builds AppState, spawns 3 Tokio tasks
├── config.rs            # Parses config.toml + resolves *_env secrets
├── db/
│   ├── mod.rs           # SQLite pool, WAL setup, migration runner
│   ├── threads.rs       # Container queries, FTS5 search, container/label mutations
│   ├── rules.rs         # sender_rules CRUD and matching logic
│   └── outbox.rs        # Enqueue, cancel (undo), claim due jobs, mark sent/failed
├── imap/
│   ├── client.rs        # async-imap TLS session, X-GM-* fetch/store, APPEND
│   ├── sync.rs          # Initial backfill + persistent IMAP IDLE loop + command consumer
│   └── parse.rs         # mail-parser (MIME -> text/HTML/ICS) + ammonia sanitizer
├── sender/
│   ├── mod.rs           # EmailSender trait, OutgoingEmail, identity router, MIME builder
│   ├── cloudflare.rs    # reqwest POST to Cloudflare Email Sending REST API
│   ├── resend.rs        # reqwest POST to Resend REST API
│   └── ses.rs           # lettre async SMTP transport for AWS SES
├── triage/
│   ├── rules.rs         # Deterministic triage (sender_rules, List-Unsubscribe, auto-clear waiting)
│   └── ai.rs            # LLM triage fallback, draft generation, structured extraction
├── kaihuman.rs          # Async HTTP client pushing promoted threads & extracted JSON
└── web/
    ├── mod.rs           # Axum router, AppState, rust-embed static asset serving
    ├── sse.rs           # Broadcast channel pushing live events to browser
    ├── routes.rs        # HTMX fragment endpoints + JSON endpoints for SolidJS islands
    └── templates.rs     # Compile-time HTML templates (maud / askama)
```

### Tokio Task Coordination
`main.rs` initializes a shared `Arc<AppState>` containing the SQLite pool, the `SenderRegistry`, a `tokio::sync::broadcast::Sender<UiEvent>` (for SSE), and a `tokio::sync::mpsc::Sender<ImapCommand>` (for outbound IMAP mutations like label updates and `APPEND`).

1. **Task 1 — IMAP Sync Worker (`imap/sync.rs`):**
   * Connects to `[Gmail]/All Mail`, runs delta sync using `last_uid` / `MODSEQ`, then enters `IMAP IDLE`.
   * Multiplexes `IDLE` notifications with incoming `ImapCommand`s from the `mpsc` channel (breaking `IDLE` cleanly to execute `UID STORE +X-GM-LABELS` or `APPEND`).
   * On new mail: parses MIME -> runs deterministic triage -> optionally runs AI triage -> writes to SQLite -> syncs `c/*` label to Gmail -> emits SSE event.
2. **Task 2 — Outbox Worker (`db/outbox.rs` + `sender/`):**
   * Polls `outbox` every 2 seconds for rows where `status = 'queued'` and `send_at <= now`.
   * Resolves `from_identity` -> dispatches via matching `EmailSender` -> builds raw RFC 2822 bytes -> sends `ImapCommand::AppendSent` so the sent copy lands in `[Gmail]/Sent Mail` with matching `In-Reply-To` and `References` headers.
3. **Task 3 — Web Server (`web/mod.rs`):**
   * Serves HTMX fragments and SolidJS island bundles.
   * All reads hit SQLite directly. All mutations update SQLite optimistically and enqueue background `ImapCommand` or `kaihuman` webhook tasks.

---

## 7. Core Functional Specifications

### 7.1 Gmail IMAP Extensions
* **Fetch:** Request `(UID FLAGS INTERNALDATE X-GM-MSGID X-GM-THRID X-GM-LABELS RFC822)` against `[Gmail]/All Mail`.
* **Labels:** Map containers to Gmail labels with prefix `c/`:
  * `c/screener`, `c/needs-answer`, `c/waiting`, `c/feed`, `c/paper-trail`
  * Moving a thread to `done` removes `\\Inbox` and any active `c/*` labels via `UID STORE <uid> -X-GM-LABELS (\\Inbox "c/needs-answer")`.
* **Deep Archive Search:** When a user searches beyond the local SQLite window, issue `UID SEARCH X-GM-RAW "<query>"` and hydrate matching messages on demand.
* **Sent Mail Threading:** After any external provider sends a message, construct the RFC 2822 message with the exact `Message-ID`, `In-Reply-To`, and `References` headers and execute `APPEND "[Gmail]/Sent Mail" (\Seen) {<bytes>}`. Gmail automatically threads it into the matching `X-GM-THRID`.

### 7.2 Pluggable `EmailSender` Trait
```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutgoingEmail {
    pub from: String,
    pub from_name: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub text: String,
    pub html: Option<String>,
    pub message_id: String, // Generated locally as <uuid@domain> for deterministic threading
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone)]
pub struct SendResult {
    pub provider_id: String,
    pub message_id: String,
}

#[async_trait::async_trait]
pub trait EmailSender: Send + Sync {
    async fn send(&self, email: &OutgoingEmail) -> Result<SendResult, SendError>;
}
```
* **Cloudflare (`sender/cloudflare.rs`):** `POST https://api.cloudflare.com/client/v4/accounts/{account_id}/email/sending/send` with Bearer token. *(Note: Requires Workers Paid plan to email arbitrary external recipients.)*
* **Resend (`sender/resend.rs`):** `POST https://api.resend.com/emails` with Bearer token and `headers` map for `Message-ID`, `In-Reply-To`, `References`.
* **AWS SES (`sender/ses.rs`):** Uses `mail-builder` to serialize `OutgoingEmail` to raw RFC 2822 bytes and dispatches via `lettre` over STARTTLS SMTP (`email-smtp.<region>.amazonaws.com:587`).

### 7.3 HEY-Style Triage & Automation
When a new message arrives in `[Gmail]/All Mail`:
1. **Auto-Clear `waiting`:** If the thread is currently in `waiting` and `from_addr` is not one of the user's configured `identities`, automatically move the thread to `needs-answer`.
2. **Sender Rules:** Check `sender_rules` (exact email match first, then `@domain` match):
   * `block` -> move to `done` (archive in Gmail).
   * `allow` -> route to `target_container`.
3. **Header Heuristics:** If no rule matches and `List-Unsubscribe` header is present, suggest `feed` in the Screener UI.
4. **Unknown Senders:** Place in `screener`. Approving a sender in the UI inserts a `sender_rules` row and moves the thread to the chosen container.

### 7.4 Security & HTML Sanitization
* Parse HTML bodies server-side with `ammonia`.
* **Spy-Pixel Blocking:** Strip or rewrite external `<img>` `src` attributes to a placeholder by default; offer a per-message "Load remote images" button (or proxy through the backend).
* **Sandboxed Rendering:** Render sanitized HTML inside `<iframe sandbox="allow-popups allow-popups-to-escape-sandbox" srcdoc="...">` so newsletter CSS cannot leak into the app UI.

### 7.5 `kaihuman` Integration
* **Manual Promotion:** Pressing `k` on a thread (or clicking "Send to kaihuman") sends a `POST` request to `config.kaihuman.webhook_url`:
  ```json
  {
    "source": "email_client",
    "gm_thrid": "182930192830192",
    "deep_link": "https://mail.internal.local/threads/182930192830192",
    "subject": "Invoice #2026-041",
    "from": "billing@vendor.com",
    "snippet": "...",
    "extracted": {
      "type": "task_or_invoice",
      "due_date": "2026-12-15",
      "summary": "Pay invoice #2026-041"
    }
  }
  ```
* Store the returned `kaihuman` entity ID in `threads.kaihuman_ref` and display a badge/link in the thread header.

### 7.6 Calendar Strategy (Pragmatic Scope)
* **v1 (In-Email `.ics`):** Detect `text/calendar` MIME parts during `mail-parser` ingestion (`has_ics = 1`). Render an inline RSVP card (Accept / Tentative / Decline) that replies with a standard `METHOD:REPLY` `.ics` attachment via `EmailSender`.
* **v2 (Agenda Strip):** Add a read-only Today / Next 7 Days agenda sidebar backed by the Google Calendar API (using a personal Google Cloud OAuth app set to "In production / unverified" to obtain long-lived refresh tokens without the 7-day Testing expiration). Do **not** build a full drag-and-drop calendar grid.

---

## 8. Frontend & UX Specification

### Key HTTP Routes
* `GET /` — App shell (container sidebar, thread list, reading pane, SSE listener).
* `GET /containers/:name` — HTMX fragment: thread list for `screener`, `needs-answer`, `waiting`, `feed`, `paper-trail`, or `done`.
* `GET /threads/:gm_thrid` — HTMX fragment: full thread view with sanitized messages + reply trigger.
* `GET /search?q=...` — HTMX fragment: instant SQLite FTS5 results (+ button to fall back to Gmail `X-GM-RAW`).
* `POST /threads/:gm_thrid/container` — Moves thread container, updates SQLite, queues Gmail `X-GM-LABELS` sync.
* `POST /screener/decide` — Creates `sender_rules` entry (`allow`/`block`) and routes thread.
* `POST /send` — Enqueues `OutgoingEmail` into `outbox` (returns Undo Send toast with `outbox_id`).
* `DELETE /outbox/:id` — Cancels queued email before `send_at`.
* `POST /threads/:gm_thrid/kaihuman` — Promotes thread to `kaihuman`.
* `GET /events` — SSE stream for real-time inbox updates.

### Keyboard Shortcuts (SolidJS Island)
* `j` / `k` — Next / previous thread
* `Enter` / `o` — Open thread
* `e` — Archive (move to `done`)
* `r` — Reply (opens Markdown composer with auto-selected matching `From:` identity)
* `w` — Move to `waiting`
* `p` — Promote to `kaihuman`
* `Cmd+K` / `Ctrl+K` — Command palette (jump to container, search, or trigger AI draft)

---

## 9. Phased Implementation Plan

### Phase 1: Core Loop (MVP)
- [ ] Scaffold Cargo project, `config.toml` loader, SQLite WAL pool, and `001_init.sql` migrations.
- [ ] Implement `imap/client.rs` and `imap/sync.rs` (initial backfill + `IDLE` loop + `X-GM-THRID` / `X-GM-LABELS`).
- [ ] Implement `mail-parser` ingestion + `ammonia` HTML sanitization.
- [ ] Implement `EmailSender` trait with Cloudflare, Resend, and AWS SES (`lettre`) providers + `outbox` worker + IMAP `APPEND` to `[Gmail]/Sent Mail`.
- [ ] Build minimal Axum + HTMX UI for container views, thread reading, FTS5 search, and Markdown compose/reply.

### Phase 2: HEY Workflow & `kaihuman`
- [ ] Implement `sender_rules` table, Screener UI, and auto-clearing `waiting` on incoming replies.
- [ ] Add SolidJS islands for keyboard navigation, `Cmd+K` palette, and Undo Send toast.
- [ ] Implement `kaihuman.rs` webhook client and one-keystroke promotion (`p`).
- [ ] Add SSE live updates (`GET /events`) so new mail appears without page reload.

### Phase 3: AI & Calendar
- [ ] Add `triage/ai.rs` for optional auto-triage suggestions, context-aware reply drafting, and structured extraction for `kaihuman`.
- [ ] Implement inline `.ics` parsing and RSVP reply generation.
- [ ] Add lightweight 7-day Google Calendar agenda strip.