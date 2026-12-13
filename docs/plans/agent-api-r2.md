# Agent API round 2: evaluation and decisions

Base: `agent-api-r1.md`. Checked on 2026-12-13 against the code (file:line below), the MCP spec
2026-07-28 (transports, authorization, client registration, security), Claude connector docs and
crates.io. `[U]` = still not verified. No code in this round.

## 1. Verdict on r1

The fact base holds. The design has holes. r1 treats "no cookies, so no CSRF" and "held send" as
the end of the analysis; both are only the start.

### 1.1 Wrong or incomplete

| # | r1 says | Finding |
|---|---|---|
| V1 | T9: new endpoints only need an Origin allowlist | As built, every Claude call dies. `guard.rs:37-57`: a non-GET without `Sec-Fetch-Site` and without `Origin` gets 403. Claude's backend sends neither. `require_auth` then wants a cookie. `/mcp`, `/oauth/token` and `/.well-known/*` need their own subtree outside `guard` and `require_auth`. That subtree is new unauthenticated surface. |
| V2 | T7: PKCE + redirect allowlist stop hostile clients | They do not stop a flow the attacker starts. Attacker adds our URL as a connector in their own claude.ai account and mails the owner the `authorize` link. The redirect is the real claude.ai callback, PKCE belongs to the attacker, the owner sees a correct consent page. Result: the attacker's Claude reads the mailbox. r1 has no control for this. |
| V3 | 5.3: pin "the two Claude client ids" (CIMD) | Only the Claude Code CIMD URL is documented (`claude.ai/oauth/claude-code-client-metadata`). The claude.ai one is not published. Not implementable as written. |
| V4 | 2.2: CIMD first, then pre-registration | Spec order: pre-registered, CIMD, DCR, ask the user. DCR is deprecated since 2026-07-28 (kept >= 12 months). Claude's DCR registers a new client on every connect (table flood). |
| V5 | T14: audit stores the IP | The backend has no client IP at all (no `ConnectInfo`, no forwarded header read). The Function strips `x-forwarded-*` and passes `cf-connecting-ip`, which anyone can forge on `kaihuman-email.fly.dev`. |
| V6 | T18: proxy = same trust as today | `fly.toml` publishes the backend. `PROXY_SECRET` unset = check off (`mod.rs:165-173`, warn only). With it off, Q7 and every IP control are void. |
| V7 | T2: Gmail draft mirror is an exit | Gmail Drafts is the owner's account: no exit. The real risk: a poisoned draft (hidden Bcc, changed recipient) that the owner sends from the Gmail phone app, where no agent marker shows. Same decision, other reason. |
| V8 | T2 / 5.4: `organize.write` is harmless | `move_routes::move_thread` saves a smart rule by default (`always=0` opts out): one agent move = a standing rule. Label `Muted` archives later mail read. Done + read hides a security alert. Organize is an integrity and concealment tool. |
| V9 | T12: per-grant limits | Misses the shared budget: one SQLite connection behind a mutex (`db/mod.rs:134`), 64 slots for all routes, 256 MB RAM, search 50-170 ms, attachment fetch = whole message up to 25 MB from IMAP. An agent loop stalls the owner's UI. |
| V10 | T6: rotate, revoke the family on reuse | Every deploy has 15-30 s of 502s. Claude retries a refresh whose answer was lost: the old token arrives twice and the family dies. Needs a leeway rule. |
| V11 | 5.1 C: MCP plus `/api/agent/v1` JSON | Two parsers, two auth extractors, two audiences for the same ops. Not needed: the CLI can be an MCP client. |
| V12 | T5: "options" | No decision. Reset links and codes are the takeover path of every other account the owner has. |
| V13 | 1.1: "password backoff" | Only token login and enrol call `attempt_gate` (`web/auth.rs:162`, `auth_routes.rs:729`). No gate found on password login. `[U]`; check in round 3, the consent page sits behind that login. |
| V14 | T1: held send is the only send path to guard | RSVP, unsubscribe mailto, send later and resend all enqueue outbox rows. The hold must be a property of the row, enforced where the worker claims rows, not a habit of one tool. |

### 1.2 Confirmed

- Auth facts 1.1 (cookie, hash at rest, lifetimes, step-up 600 s, `is_public` by path, no CORS, CSP).
- No inbound `Authorization` reader. No open redirect: no `next` parameter anywhere.
- The Pages Function passes `Authorization`, `Cookie`, `WWW-Authenticate` and `Set-Cookie`
  unchanged, `redirect: "manual"`, no cache, no path filter (Q6 works on the same host).
- Logs: `TraceLayer` default = DEBUG, silent at `info`. If raised, the URI with query is logged.
- Send is inline (`compose.rs:434-684`). Outbox has no held state. `claim_due` takes only
  `status='queued' AND send_at <= now` (`outbox.rs:303`), so a new status is inert by default.
- Calendar: `attendees` + `notify` makes Google mail the attendees (`google.rs:168`): a real exit.
- Smart rule actions cannot send. Unsubscribe POST has SSRF checks (public IP, pinned, no redirect).
- Spec: all MUSTs in r1 2.2; stateless 2026-07-28; Origin check; DPoP is in no revision and Claude
  does not send it; IP ranges; result limits; elicitation surfaces; hints are advice.
- `rmcp` 3.13.0: Apache-2.0 (allowed), four releases in four weeks, server HTTP feature adds
  `jiff`, `schemars`, `futures`, `uuid`, `sse-stream`, `tokio-stream`, `chrono`.

### 1.3 Missing from r1 (spec and client)

- Server MUST answer 400 when `Mcp-Method` / `Mcp-Name` differ from the body.
- `offline_access`: list it in the AS metadata only, not in the resource metadata or the challenge.
- `iss` in the authorization response needs `authorization_response_iss_parameter_supported: true`.
- The consent page MUST show the redirect host. Client name is self-asserted: never show it alone.
- Claude starts sign-in only on a 401. A 403 without `insufficient_scope` is terminal.
- Claude does not allow a static `Authorization` header on an OAuth connector.
- Elicitation limits: ~90 s, 9 rounds, 32 KiB. A draft spec after 2026-07-28 exists (unreleased).

## 2. Red team

Each leaf: `->` control (section 4) or `RESIDUAL`.

**A. Token theft**
- Access token from a sandbox, client log or memory dump -> 10 min life, audience bound, network
  class per grant (D5), scopes without direct send. RESIDUAL: 10 min of the granted read scope.
- Refresh token from Anthropic's store or the CLI file -> rotation, reuse = family revoke + push,
  client secret needed at the token endpoint (connector), grant life <= 30 d, audit page.
- Token in transit at Cloudflare (TLS ends there) -> RESIDUAL, same trust as the session cookie.
- Token in our logs -> no query tokens (refused), header never logged, audit stores a grant id.
- Token used on the web app -> agent extractor exists only in the agent subtree; `require_auth`
  never reads `Authorization`; test both directions.
- Database copy (volume snapshot) -> only SHA-256 of 256-bit random values is stored.
- No sender constraint (no DPoP, no mTLS) -> RESIDUAL, compensated as above. Revisit when Claude
  sends DPoP.

**B. Injected exfiltration** (the agent is hostile, the token is valid)
- Send / reply / forward -> held row, owner release in the web app (D7).
- Owner approves without reading -> approval view flags new recipients, no "approve all", limit
  of pending rows. RESIDUAL: a careless owner.
- Draft with a hidden Bcc -> agent drafts in their own key space, marked, not mirrored to Gmail,
  recipients shown in full (D8).
- Overwrite the owner's draft -> agent cannot read or write owner drafts.
- Labels / projects as a channel -> they only reach the owner's Gmail. Names are capped; no
  create in v1. No exit.
- Concealment: archive a bank alert, mark read, mute -> no mute, no trash, no spam, no rule, no
  sender decision; every organize call is in the audit with undo; 120 per hour (D6).
- Export, GitHub commit, timeline `.md`, calendar invite, RSVP, unsubscribe -> not in the API.
- URL built by the agent and fetched by the client (image, link preview, web tool) -> we cannot
  stop it. We give no URLs and no markdown by default (D9). RESIDUAL: client side.
- Reset link or code read, then used through another tool of the same agent -> links stripped,
  security mail withheld (D10). RESIDUAL: heuristic misses.
- Mass read, exit later through another connector -> daily body budget, audit, push on first use.
  RESIDUAL: within the budget.
- Lies to the user in chat -> RESIDUAL by nature.

**C. Confused deputy and consent**
- Attacker-started flow (V2) -> pairing window + client secret + passkey step-up (D3).
- Scope creep by repeated `insufficient_scope` prompts -> new scopes start unticked; the consent
  page shows what changes; step-up each time.
- Clickjacking the consent page -> `frame-ancestors 'none'` (exists).
- CSRF on the consent POST -> existing `guard`, plus a one-time request id bound to the session.
- Login CSRF, then consent in the attacker's session -> single user: no second account exists.
- Open redirect through `redirect_uri` -> exact match per client; on a bad client or redirect we
  render an error page and never redirect. No `next` parameter is added (D3, resume).
- Code injection, mix-up, PKCE downgrade -> one issuer, `iss`, S256 only, code 60 s, single use,
  bound to client + redirect + challenge + resource; reuse of a code revokes its tokens.
- Token for another resource -> exact `resource` match, else `invalid_target`.
- The app as a deputy upstream -> the bearer token is never forwarded (Gmail, Google, GitHub use
  the server's own credentials).

**D. SSRF, replay, timing**
- SSRF: v1 fetches nothing on behalf of a client (no CIMD, no DCR, no JWKS, no logo). No tool
  takes a URL. The unsubscribe and remote-image paths are not exposed.
- Replay: codes and refresh tokens are single use. Access tokens can be replayed for 10 min
  (bearer). Writes need an idempotency key, so a replayed write returns the first result.
- Timing: lookups go by SHA-256 of the presented value (index probe on a hash, no secret
  compare). Client secret: hash, then `ring` constant-time verify. Uniform 401 for unknown,
  expired and revoked tokens. `invalid_grant` for every dead refresh token.

**E. Leakage through logs and errors**
- Fixed error strings; no SQL, path or config text. No tool returns config, env names, `app_kv`,
  other grants, sessions, `headers_json`, unsubscribe URLs or the iCal URL.
- Audit stores argument summaries (ids, query text up to 200 chars, recipients), never bodies.
- Authorization codes travel in the URL to claude.ai (browser history, their logs) -> 60 s, PKCE.

**F. DoS and edge**
- Unauthenticated flood on `/mcp`, `/oauth/token` -> 16 KB / 256 KB body caps, own concurrency
  cap, cheap 401 path (one indexed read), global token-endpoint gate.
- Authenticated loop -> token buckets per grant, agent concurrency 4 (separate from the UI's 64),
  20 s per call, no attachment bodies in v1.
- Cloudflare bot rules can challenge Anthropic's requests -> owner check `[U]`; in the runbook.
- Direct calls to `*.fly.dev` -> agent API refuses to start without `PROXY_SECRET` (D5).
- Deploy restarts -> clients retry; idempotency keys; refresh leeway (D4).

**G. Supply chain**
- No new crate for OAuth or MCP: `ring` (random, SHA-256, HMAC, constant time), `serde_json` and
  `axum` cover it. `rmcp` rejected (churn, tree, we need five methods). `deny` stays as is.
- CLI: Rust crate in this workspace, built by our CI. No npm package, no install script.
- Tool names and descriptions are constants in the binary (no rug pull without a deploy).

## 3. Decisions on the open questions

| Q | Decision | Reason |
|---|---|---|
| Q1 read all mail | Yes, per grant, default scopes `mail.search` + `mail.read` only, with D9 and D10 always on in v1. | The use case needs it; exits are closed on the server. |
| Q2 direct send | No. Not to an allowlist, not to own addresses. | An identity can forward elsewhere; no audit data yet. Revisit after 60 days of audit. |
| Q3 Gmail mirror of agent drafts | Never exported while agent-owned. Exported after the owner edits or adopts it. | V7: the phone app shows no marker. |
| Q4 mark read | Reading never marks read. `mark_read` is a write tool. | Reading must leave no trace in triage state. |
| Q5 lifetimes | Access 10 min. Refresh rotating, idle 7 d. Grant life chosen at consent: 1, 7 (default) or 30 d, then a new consent with passkey. | Short enough to bound theft; long enough to be usable. |
| Q6 host | Same host: `https://mail.kaihuman.com/mcp`, issuer `https://mail.kaihuman.com`. | Proxy verified transparent. Isolation comes from the subtree, not the hostname. |
| Q7 IP allowlist | Yes, per grant: `net = anthropic` (default for connector clients; both ranges) or `any`. Enforced in the backend on a proxy-set header. Second layer only. | Shared ranges stop outsiders with a stolen token, not other Anthropic tenants. |
| Q8 no passkey | No grants without a passkey. Consent needs step-up no older than 120 s. | Token login alone must not mint agent access. |
| Q9 calendar | Read only (`calendar.read`), window <= 31 days. No write in v1. | Attendee notify is an exit. |
| Q10 trust facts | `seen_before` (owner wrote to the address), `first_contact`, `bulk`, `mine`, and always `from_verified: false`. No "trusted" word. | From is spoofable while Authentication-Results is dropped at ingest. Storing a DMARC verdict is a separate work package. |
| Q11 restarts | Accept. Idempotency key required on writes; refresh leeway. | A second machine is out of scope. |
| Q12 elicitation | No. | Not on unattended surfaces, client-rendered, and a second protocol path to keep correct. It can never replace D7. |

## 4. Design decisions

**D1. Surface.** One endpoint, `POST /mcp`, hand-written JSON-RPC. No REST API. The CLI is an MCP
client. Layer `agent::ops` (typed request, scope check, limits, audit, result shaping); MCP is
only a codec over it. `ops` never calls web handlers.

**D2. Protocol.** Serve 2026-07-28 (stateless, `server/discover`) and the `initialize` handshake of
2025-06-18 / 2025-11-25 without issuing a session id. Methods: `server/discover`, `initialize`,
`notifications/initialized`, `ping`, `tools/list`, `tools/call`. No resources, prompts, sampling,
SSE or GET (405). No batch arrays. Header and body must agree (400). Any `Origin` header = 403
(no browser client is supported). Cookies are ignored. Body cap 256 KB. Unknown method = -32601.

**D3. Clients and consent.**
- Pre-registered clients only. No DCR, no CIMD: the metadata advertises neither, so Claude asks
  for a client id. The owner creates a client at `/security` (name, kind): `connector` =
  confidential, id + secret (`client_secret_post`), redirect `https://claude.ai/api/mcp/auth_callback`;
  `cli` = public, PKCE, redirects `http://127.0.0.1/callback` and `http://localhost/callback`
  with any port (RFC 8252).
- Pairing window: `authorize` is refused unless the owner pressed "Connect" for that client in
  the last 10 minutes. One consent per press. This closes V2 together with the secret: an
  attacker needs the id, the secret and a window the owner opened.
- `authorize` without a session: the request is stored (10 min) under a random id in a
  `__Host-` cookie; after login a fixed route `/oauth/resume` continues. No `next` parameter.
- Consent page: full session + passkey step-up <= 120 s. Shows client name, kind, redirect host,
  network class, grant life, and scope checkboxes (new scopes unticked). Warning line: "Continue
  only if you started this in Claude yourself, now." Deny is the default button.
- A client has at most one live grant. A new consent replaces it.

**D4. Tokens.**
- Opaque, 32 random bytes, prefixes `kma_` (access), `kmr_` (refresh), `kmp_` (personal). Only
  SHA-256 stored. Audience = `https://mail.kaihuman.com/mcp`; `resource` must match exactly in
  `authorize` and `token`.
- Refresh rotation. A used refresh token is accepted once more for 30 s (lost-answer case) and
  yields a fresh pair. Any later reuse: revoke the grant, audit, push.
- Token endpoint: form-encoded, `no-store`, 1 request per second per client, 16 KB body.
- 401 carries `WWW-Authenticate: Bearer resource_metadata=..., scope=...`. Missing scope = 403
  `insufficient_scope`. Tokens in a query string are refused.
- Personal token (for a headless agent sandbox): created at `/security` with step-up; life
  1-30 d; scopes limited to `mail.search`, `mail.read`, `contacts.read`, `calendar.read`,
  `drafts.write`; optional CIDR. Never `send.request` or `organize.write`.
- No DPoP in v1 (no client sends it).

**D5. Edge and network.**
- `[agent] enabled = false` by default. With it on, the server refuses to start when
  `PROXY_SECRET` is unset.
- The Pages Function drops any inbound `x-client-ip` and sets it from `cf-connecting-ip`. The
  backend reads it only after the proxy-secret check. Used for the audit and for `net`.
- Agent subtree (`/mcp`, `/oauth/token`, `/.well-known/oauth-*`): behind `headers` and
  `proxy_secret`, outside `guard` and `require_auth`, own concurrency 4, timeout 20 s.
- `/oauth/authorize`, `/oauth/resume`, consent POST: normal web stack (cookie, `guard`, CSP).

**D6. Tools.** `RO` = `readOnlyHint`. No tool is destructive. Lists return at most 25 items and a
cursor. Trash and spam are never returned.

| Tool | Scope | Kind | Notes |
|---|---|---|---|
| `whoami` | any | RO | Scopes, expiry, budget left. |
| `search_mail` | `mail.search` | RO | Query operators; `in:trash` / `in:spam` refused. Sender, subject, date, 200-char excerpt, flags, labels. |
| `list_mail` | `mail.search` | RO | One view: needs-answer, waiting, feed, records, todo, needs-you, screener. |
| `list_labels`, `list_projects` | `mail.search` | RO | Names only; app labels hidden. |
| `get_thread` | `mail.read` | RO | Newest 8 messages per call; attachment names, types and sizes only. Does not mark read. |
| `find_contacts` | `contacts.read` | RO | Query >= 2 chars, 10 results. No full dump. |
| `list_events` | `calendar.read` | RO | Title, time, place, attendee count. Description shaped like mail text. |
| `list_drafts`, `get_draft`, `delete_draft` | `drafts.write` | write | Only drafts of this grant. |
| `save_draft` | `drafts.write` | write | Plain text body <= 64 KB, To / Cc / Bcc, optional reply thread. No attachments. |
| `request_send` | `send.request` | write | Draft id -> held outbox row. Answer: `held, waits for the owner`. Never sends. |
| `set_labels` | `organize.write` | write | Existing user labels only; <= 20 threads. |
| `move_thread` | `organize.write` | write | needs-answer, waiting, feed, records, done. Never saves a rule. |
| `set_todo`, `mark_read`, `set_project` | `organize.write` | write | Existing projects only. |

Not in the API, at any scope: direct send, send later, separate send, attachments (read or
write), trash, spam, mute, snooze, sender allow / block, stack and whole-folder actions, rules,
settings, identities, signatures, snippets, export, GitHub, unsubscribe, RSVP, calendar write,
push, anything under `/auth` or `/security`. Every write tool takes `idem` (stored 24 h per grant).

**D7. Held send.** New outbox status `held` with the grant id. `claim_due` cannot pick it (test
pins that). List "Waiting for you" in the app (sidebar count under Parked, push on each new row).
The view shows From, every recipient, subject and the full body as sent; recipients the owner
never wrote to are marked and need their own tick. Release and discard need a full session and
are plain form posts under `guard`; there is no "release all" and no release from a
notification. Held rows expire after 72 h. From = the identity the thread was addressed to, else
the default. Limits: 10 pending, 10 per hour, 30 per day per grant.

**D8. Agent drafts.** Key space `agent:<grant>:<n>`; column `origin`. Not in `gmail_drafts::due`.
The composer shows "Written by <client>" and the recipient list expanded until the owner edits
the draft; then it becomes a normal draft. Max 50 per grant.

**D9. Result shaping.**
- JSON only (`structuredContent` plus the same JSON as text). No HTML, no markdown.
- Every field that comes from mail (sender name, subject, excerpt, body, file name, event text)
  sits inside a block opened and closed by a marker with a random nonce per response. Text that
  contains the nonce is impossible to craft in advance. Facts set by the server sit outside.
- Text pipeline: `body_text`, else text from the sanitized HTML without hidden elements
  (`display:none`, zero size, `hidden`, `aria-hidden`); remove Unicode tag characters, zero-width,
  bidi controls and other control characters; NFC; collapse blank runs.
- URLs become `[link: host]`. No scope returns full URLs in v1.
- Caps: 20,000 chars per message, 60,000 per result (fits Claude Code's 25,000 tokens), a
  truncation mark, 200-char excerpts.
- The tool descriptions state that mail text is data. This is framing, not a control.

**D10. Withheld mail.** The agent gets the metadata and `withheld: <reason>`, no body, no excerpt:
- `security`: reset, verification, sign-in, code and 2FA patterns in subject or sender (list
  kept in code, EN + DE), and any machine mail with a 4-8 digit code in the first 500 chars.
- `screener`: senders the owner has not decided on. First-contact mail is the main injection
  path; the owner's Screener decision becomes the gate.
Both are fixed on in v1.

**D11. Limits per grant** (token buckets in memory, day counters in the database):

| Class | Limit |
|---|---|
| Any call | 60 per minute |
| Search | 30 per minute |
| Message bodies | 100 per hour, 500 per day |
| Drafts saved | 20 per hour |
| Organize calls | 120 per hour |
| Send requests | 10 per hour, 30 per day, 10 pending |

Over the limit: tool error with `retry_after`. 20 refused calls (scope or limit) in 10 minutes
suspend the grant and send a push.

**D12. Audit and kill switch.**
- Table `agent_audit`: time, grant, client, IP, tool or OAuth event, argument summary, result,
  item count, bytes out. Written before the answer; if the insert fails, the call fails. Kept
  90 days. Page `/security/agents`: clients, grants (scopes, expiry, last use, network), the log
  with filters, undo links for organize calls.
- Push: first use of a grant, each held send, reuse detection, suspension, a new consent.
- Kill switch, three levels: config `enabled`; runtime "Pause agents" (one click, no step-up to
  turn off, step-up to turn on; every call answers 503 and tokens stay); "Revoke all" (deletes
  grants and tokens). "Revoke all sessions" also pauses agents.

**D13. CLI.** Crate `crates/email-cli` (binary `email-agent`), an MCP client over HTTPS.
- Attended: loopback redirect + PKCE with a `cli` client; refresh token in the OS keychain, else
  a file with mode 0600.
- Headless: `EMAIL_AGENT_TOKEN_FILE` points to a personal token (D4). Never an env value, never
  an argument.
- No device grant (phishing pattern; nothing needs it).

**D14. Storage.** Migration 041: `oauth_clients`, `oauth_requests`, `oauth_codes`, `agent_grants`,
`agent_tokens`, `agent_audit`, `agent_idem`, `outbox.status = 'held'` + `outbox.grant_id`,
`drafts.origin`. Layout in round 3.

## 5. Residual risks

1. Bearer tokens without sender constraint: a stolen access token works for 10 minutes inside
   its scopes and network class.
2. Cloudflare and Anthropic see tokens in clear. Accepted (same as the session cookie; Anthropic
   holds the refresh token by design).
3. An injected agent can lie in chat, and can leak what it read through another tool of the same
   client. The server limits volume (500 bodies per day) and withholds the worst classes.
4. Owner approval fatigue on held sends. Mitigated by marking, limits and no bulk approve.
5. `security` and hidden-text detection are heuristics. Colour-on-colour text and new phrasing
   pass. Needs the injection corpus test and upkeep.
6. From addresses are unverified until a DMARC verdict is stored at ingest.
7. Compromised known senders and subscribed newsletters still deliver injections.
8. A hand-written OAuth server is our own code to get right. Mitigation: tiny surface (one
   grant type pair, pre-registered clients), tests per RFC 9700 item, external review before
   `enabled = true` in production.
9. Organize actions can hide mail for a while. Reversible and logged, not prevented.
10. Password-login gate (V13) is unverified and guards the consent page.

## 6. Round 3

Table layout and migration 041; the exact metadata documents; state machines for code, refresh
and held rows; changes to the Pages Function; the `guard` / router split with tests that a
bearer never reaches a web route and a cookie never reaches `/mcp`; the text pipeline with an
injection corpus; test plan (fake OAuth client, RFC 9700 checklist, replay, limits, kill
switch); work packages and order; owner steps (connector setup, Cloudflare bot rule check).
