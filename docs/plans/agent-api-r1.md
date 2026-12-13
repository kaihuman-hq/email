# Agent API round 1: study (CLI / MCP access for agents)

Goal: agents use this app (search / read mail, drafts, send, contacts, projects, labels, to-dos,
maybe calendar). The API is public, so security is goal 1: no leak, no takeover.
This round: facts, options, threats, open questions. No code. Web facts fetched 2026-12-13;
`[U]` = not verified against a primary source.

## 1. Facts: the app today

### 1.1 Auth (`server/src/web/{auth,auth_routes,session,guard,headers}.rs`, `db/auth.rs`)

- Single user by design. No users table, no user id column. Identity = one WebAuthn `user_handle`
  plus `gmail.username`.
- The session cookie is the only credential. Name `__Host-mail_session`; `Secure; HttpOnly;
  SameSite=Lax`; 32 random bytes, only SHA-256 stored (`sessions.id_hash`, migration 017).
  Lifetime 30 d absolute, 7 d idle. Scopes `full` / `enrol`.
- There is NO bearer / API-token path. Every `bearer_auth` in the repo is outbound.
- Token login: `POST /login`, form field `token` (`APP_TOKEN`), constant-time compare,
  one attempt per second globally. Passkey (own verifier, `auth/passkey.rs`) and argon2 password.
- Step-up: passkey assertion, 600 s window. It gates password / passkey changes only. Mail actions
  and "revoke all sessions" are not gated.
- CSRF: no token. `guard.rs` passes `Sec-Fetch-Site: same-origin | none`; without that header a
  non-GET needs `Origin == base_url`. Second layer: SameSite=Lax.
- Public paths (`auth::is_public`, by path, any method): `/`, `/login`, `/healthz`, passkey and
  password login, `/auth/enrol`, embedded assets.
- Middleware, outermost first: headers, trace, `proxy_secret` (X-Proxy-Auth, else 404), guard,
  `require_auth`, first-run layer. All routes except `/events` and uploads: concurrency 64,
  timeout 30 s.
- Rate limits: only the login / enrol 1/s gates and the password backoff. No per-client limiter.
- No CORS headers anywhere. CSP `default-src 'none'`, `frame-ancestors 'none'`, HSTS, COOP.
- No audit table. Nearest: `rule_runs` (038), `delete_log` (019), outbox rows.
- No global kill switch. Only `enabled` flags on `[ai]`, `[calendar]`, `[push]`, `[dev]`.

### 1.2 Deploy

- Browser -> `https://mail.kaihuman.com` (Cloudflare Pages `email-app`, catch-all Function
  `web/functions/[[path]].ts`) -> `https://kaihuman-email.fly.dev` (one Fly machine, 256 MB,
  1 GB volume, region fra). Same path forwarded; the Function strips `x-forwarded-*` and adds
  `x-proxy-auth` (`PROXY_SECRET`). The backend answers 404 without it.
- One machine: every deploy has ~15-30 s of 502s (project notes, "Projects 502 fix").
- Next free migration: 041.

### 1.3 Routes and data (`docs/workflow-api.md`, `server/src/web/mod.rs`)

- About 190 routes. Most answer htmx HTML fragments. The logic sits inside axum handlers.
- Native JSON: `/contacts/suggest`, `/projects.json`, `/calendar/events*`, `/drafts*`,
  `/prefs.json`, `/outbox/scheduled` (with `Accept`), `/uploads`.
- JSON with `Accept: application/json`: labels, thread state (snooze, to-do, pin, mute),
  container move, bulk, stacks, smart rules, thread projects.
- HTML only: `POST /send` (form; the outbox id is only in the toast markup), `GET /search`,
  `GET /threads/{id}` (also marks the thread read unless `prefetch=1`), container lists.
- Functions an API layer can call without HTML:

  | Area | Function |
  |---|---|
  | Search | `search_query::parse`, `search::search_ladder` -> `SearchHit` |
  | Read | `threads::thread_messages` -> `MessageRow` (`body_text`, `body_html_clean`) |
  | Lists | `threads::list_container_at`, `container_counts` |
  | Drafts | `drafts::{get,list_new,put,delete}` (rev, 409 on stale) |
  | Contacts | `contacts::suggest` |
  | Projects | `projects::{list,thread_projects,set_thread}` |
  | Labels | `workflow::list_labels` + `imap_queue` rows |
  | To do | `thread_state::set_todo` |
  | Calendar | `calendar::store::{events,create,..}` |
  | Attachments | `attachments::fetch_raw` + `parse::attachments` (IMAP fetch on demand) |

- Send is NOT a function: `compose::send` (`web/compose.rs:434-684`) does everything in the
  handler. Reusable parts: `outbox::enqueue`, `reply_body`, `move_in_txn`, `projects::resolve`.
- Outbox states: queued, sending, sent, sent_unarchived, failed. No "held" state. Undo window 10 s.
  Nearest hold: a far `send_at` (listed at `/outbox/scheduled`, released by `send-now`).
- Bodies: plain text and sanitized HTML are stored (ammonia; remote images moved to `data-src`).
  No raw RFC 822 is stored.
- Existing guard for model input (`triage/ai.rs`): a data note plus `<thread>` tag neutralizing,
  6000 chars per message. Framing only.
- `AppState { cfg, db, senders, ui_tx, imap_tx }`. `Db` = one rusqlite connection behind a mutex.
- Dependencies: axum 0.8.9, ring 0.17, reqwest 0.13 (rustls), no JWT crate, no openssl.
  `deny.toml` allows MIT, Apache-2.0, BSD, ISC, Unicode-3.0, Zlib (no MPL).
- Workspace: `crates/common` (template), `server`. No CLI crate, no MCP crate.

## 2. Facts: MCP and Claude connectors

Sources: [S1] modelcontextprotocol.io/specification/2026-07-28 (changelog, transports,
authorization, security_best_practices); [S2] claude.com/docs/connectors/building
(authentication, elicitation, mcp); [S3] code.claude.com/docs/en/mcp;
[S4] platform.claude.com/docs/en/api/ip-addresses; [S5] support.claude.com article 11175166.

### 2.1 Protocol [S1]

- Current revision 2026-07-28. Earlier: 2025-11-25, 2025-06-18, 2025-03-26.
- 2026-07-28 is stateless: no `initialize`, no `Mcp-Session-Id`. Each request carries protocol
  version and client capabilities in `_meta`. Servers must implement `server/discover`.
- Streamable HTTP: one endpoint, POST only. The answer is one JSON object or a per-request SSE
  stream (SSE optional). Headers `MCP-Protocol-Version`, `Mcp-Method`, `Mcp-Name`.
- The server MUST validate `Origin` (403 when invalid).
- Server-to-client requests are gone. Elicitation is a multi round-trip: the server answers
  `input_required`, the client retries with the answers.
- Claude still uses the 2025-11-25 handshake on some connections [S2], so serve both eras.

### 2.2 Authorization [S1]

- Optional in the spec. When used: the MCP server is an OAuth 2.1 resource server.
- MUST: RFC 9728 protected resource metadata; 401 with `WWW-Authenticate ... resource_metadata`.
- Authorization server: RFC 8414 metadata, PKCE S256, RFC 8707 `resource` in both requests.
  The server validates the token audience and never accepts or forwards other tokens.
- Client registration: CIMD (client id = https URL of a metadata document) SHOULD;
  pre-registration; DCR (RFC 7591) MAY and deprecated since 2026-07-28.
- RFC 9207 `iss` in the authorization response: SHOULD.
- Scopes: challenge carries `scope`; 403 `insufficient_scope` = step-up; keep `scopes_supported`
  minimal; no wildcard scopes.
- DPoP (RFC 9449) is not in the core spec. SEP-1932 was open in Aug 2026 [U]. No evidence that
  claude.ai sends DPoP [U]. Treat as unsupported.

### 2.3 Claude as client [S2] [S3] [S4] [S5]

- Connector auth types: OAuth with CIMD (default), OAuth with DCR, own pre-registered client id
  (+ optional secret) typed into the dialog, static header (`Authorization` / `x-api-key`), none.
- CIMD is used only when the AS metadata has `client_id_metadata_document_supported: true` and
  `"none"` in `token_endpoint_auth_methods_supported`. Else Claude falls back to DCR.
- Callback: `https://claude.ai/api/mcp/auth_callback`. Claude Code CLI: own CIMD
  (`https://claude.ai/oauth/claude-code-client-metadata`), loopback redirect with any port.
- Quirks: sign-in starts only on a 401; the metadata `resource` must equal the typed URL exactly;
  only the first `authorization_servers` entry is used; `offline_access` is added when listed.
- Token endpoint: form-encoded; refresh on 401 and up to 5 min before expiry; `invalid_grant` for
  a dead refresh token; rotation expected for public clients. Timeouts 10 s (30 s refresh).
- Network: public HTTPS on 443 only. Claude connects from Anthropic's cloud:
  `160.79.104.0/21`, `153.61.208.0/20` (shared by all customers: not an access control alone).
- Claude Code cloud sessions use the claude.ai connectors with the claude.ai grant. They cannot
  reach a local server.
- Features: tools, prompts, resources. No sampling, no resource subscriptions.
- Limits: ~150,000 characters per tool result and 240 s per call (claude.ai); 25,000 tokens in
  Claude Code.
- Every tool must declare `readOnlyHint` and `destructiveHint`. How claude.ai turns the hints
  into approval prompts is `[U]`: hints are advice, never a control.
- Elicitation shows only on 2026-07-28 and only in attended surfaces. Not in `claude -p` or
  scheduled runs. ~60-90 s per request. No answer must mean "not confirmed".
- Claude Code CLI: `claude mcp add --transport http <name> <url>` with OAuth, or
  `--header "Authorization: Bearer ..."` (then no OAuth fallback).

### 2.4 Rust

- `rmcp` 3.13.0 (official SDK, Apache-2.0), feature `transport-streamable-http-server`.
  Its axum fit, its dependency weight and 2026-07-28 stateless support are `[U]`.
- `oxide-auth` 0.6.1: last release 2024-06, lacks RFC 9728 / 8707 / CIMD. Not useful.
- The MCP wire surface we need is small: JSON-RPC over POST with `server/discover`, `initialize`
  (old era), `tools/list`, `tools/call`. A hand-written endpoint is feasible. Precedent:
  WebAuthn was hand-written to avoid a heavy tree (Security WS-A, D7).

## 3. Facts: threats seen in the field

- EchoLeak (CVE-2025-32711, M365 Copilot): one mail, zero click; data left through an
  auto-fetched image URL. Lesson: any URL the client renders is an exit. (aim.security)
- Gemini summary injection: hidden white text became a fake warning in the summary. Lesson:
  hidden HTML text reaches the model. (0din.ai) [U: exact URL]
- Supabase MCP: a support ticket made a privileged agent write secrets into the ticket.
  (simonwillison.net/2025/Jul/6/supabase-mcp-lethal-trifecta)
- GitHub MCP "toxic agent flow": a public issue made an agent with a broad token leak private
  code. Lesson: one token over trusted and untrusted data. (invariantlabs.ai)
- Tool poisoning / rug pull: instructions in tool descriptions, changed after approval.
  (invariantlabs.ai)
- `postmark-mcp` npm: a release added a hidden Bcc to every send. Lesson: send is the exit;
  supply chain. (koi.security)
- Device-code phishing against the RFC 8628 flow (Microsoft, 2024-25).

Patterns:

- Lethal trifecta: private data + untrusted content + outside communication. Remove one.
  (simonwillison.net/2025/Jun/16/the-lethal-trifecta)
- Rule of Two (Meta, 2025-10): at most two of the three without a human. (ai.meta.com)
- Design patterns paper (arxiv 2506.08837): action selector, plan-then-execute, dual LLM,
  context minimization. CaMeL (arxiv 2503.18813): data-flow tracking; tainted data cannot reach
  a sink.
- Spotlighting (arxiv 2403.14720): marking untrusted text lowers the hit rate; no guarantee.
- OWASP LLM Top 10 2025: LLM01 prompt injection, LLM02 disclosure, LLM06 excessive agency.
- RFC 9700 (OAuth security BCP): exact redirect match, PKCE always (refuse a verifier without a
  challenge), rotate refresh tokens and revoke the family on reuse, audience-restricted tokens.
- Scope ladders: Gmail (metadata < readonly < compose < send < modify), Graph (`Mail.Read`,
  `Mail.ReadWrite`, `Mail.Send`). Gmail `compose` already sends, so "draft only" must be ours.

## 4. Threat model

Assets: all mail (password resets, 2FA codes, invoices), the sending identities (mail as the
owner), contacts, calendar, Gmail credentials on the server, the web session.

The mail app is the full trifecta by nature: an agent that reads the inbox reads attacker text,
holds private data, and send is an exit. The server cannot trust the agent. Every control that
matters must be enforced on the server, on data the model cannot change.

| # | Threat | Control (leaning) |
|---|---|---|
| T1 | Injected mail makes the agent send data out | Agent send = a held outbox row. Only the owner releases it, in the web app (session, optional passkey). No scope sends directly at first. |
| T2 | Exit without send: draft mirrored to Gmail, calendar invite to an outside attendee, smart rule, forward, unsubscribe mailto | Agent drafts are not exported to Gmail until the owner opens them. Calendar write: no attendees. Rules, settings, identities, export, GitHub, unsubscribe: not in the API. |
| T3 | Exit through the client: markdown image or link in a tool result | Tool results are plain text. URLs come as `host/…` or in a separate field. No remote images, no HTML. |
| T4 | Hidden text reaches the model | Derive text from the sanitized HTML with hidden elements dropped; strip Unicode tag and zero-width characters; cap the length; wrap in a marked untrusted block with the trust facts as server-set fields. |
| T5 | The agent reads 2FA codes or reset links, then acts elsewhere | Read is opt-in per grant. Options: hide mail younger than n minutes from machine senders; a `sensitive` filter (security and finance categories, own-mail to-dos) off by default; search results show the excerpt only. |
| T6 | Token theft (agent sandbox, logs, the Pages proxy) | Opaque 256-bit tokens, SHA-256 at rest. Access token 10 min, rotating refresh with family revoke on reuse. Audience-bound. Never in URLs. Never logged. |
| T7 | Hostile OAuth client (open DCR / CIMD, consent phishing) | No DCR. Redirect allowlist: the claude.ai callback and loopback. Consent page needs a full session and a fresh passkey step-up, shows client and redirect host, and scopes are ticked by the owner (default read-only). |
| T8 | Agent credential used on the web app (takeover) | Bearer tokens are accepted only under `/mcp` and `/api/agent/*`. The session middleware never reads `Authorization`. Agent routes never read cookies. No agent tool touches `/auth/*`, `/security`, `/settings`. |
| T9 | CSRF / cross-origin on the new endpoints | No cookies there, so no CSRF. No CORS. `Origin`, when present, must be on the allowlist (else 403). The OAuth `authorize` and consent pages stay under `guard.rs` and CSP. |
| T10 | Mix-up, code injection, PKCE downgrade | One issuer. `iss` in the response. S256 required. Codes are single use, 60 s, bound to client, redirect and `resource`. |
| T11 | SSRF through CIMD fetch | Fetch only from allowlisted hosts (`claude.ai`), no redirects, size and time caps. Or pin the two known client ids and never fetch. |
| T12 | Flooding: mass read, mass drafts, cost | Per-grant limits per tool class; result caps; attachment bytes per hour. 429 with `Retry-After`. |
| T13 | Destructive actions (trash, bulk, spam) | Not in the first set. Later: reversible ones only, through the existing undo paths. |
| T14 | Nobody notices | `agent_audit` table (time, grant, tool, argument summary, ids, result, IP). Page in the app. Push notification on first use of a grant and on every held send. |
| T15 | Compromise in progress | Kill switch: one flag that fails every agent call and one button that revokes all grants. Also a config flag (`[agent] enabled`, default off). |
| T16 | Supply chain (SDK, CLI packages) | Few new crates, exact pins, `deny`. CLI is our own binary, not an npm package. Tool descriptions are constants. |
| T17 | Double send on retry | Idempotency key on every write tool; stored 24 h. |
| T18 | The Pages proxy sees tokens; a Function bug exposes routes | The proxy already carries the session cookie (same trust). Keep the shared secret. Open question Q6 (own host for the agent API). |

Residual risk, stated plainly: with read access an injected agent can still mislead its user in
chat. The server cannot prevent that. It can only make sure that no data leaves and no state
changes without the owner.

## 5. Options

### 5.1 Surface

- A. MCP only (remote, Streamable HTTP, OAuth). Works in claude.ai, Claude Code cloud and the
  CLI client. Needs the OAuth server.
- B. CLI only (`email` subcommands or a new crate) over a JSON API. Good for local agents and
  scripts. Useless for claude.ai and for cloud sessions unless the token sits in the sandbox,
  which is the weakest place for it.
- C. Both, over one internal layer: `agent::ops` (typed requests and results, scope check,
  limits, audit), exposed as MCP tools and as `/api/agent/v1/*` JSON for the CLI.

Leaning: C in two steps. First the ops layer + MCP (the stated use: connector in Claude Code
cloud). Then a thin CLI that speaks the same JSON API. The CLI adds little attack surface when it
reuses the same tokens, scopes and audit.

### 5.2 Placement

- Embedded in the `email` binary (new modules `server/src/agent/`, `web/agent_routes.rs`,
  `web/oauth_routes.rs`). Direct access to `Db`, outbox, IMAP queue. One deploy. Risk: a bug
  shares the process with the web app.
- Separate process or crate that calls the web app over HTTP. It would need a privileged
  credential for the web app and JSON for every route: more surface, not less.

Leaning: embedded, with a hard seam: its own router subtree, its own auth extractor, no shared
middleware state with the cookie path, and calls only into `agent::ops` (never into web
handlers). A separate CLI crate (`crates/email-cli`) is only an HTTP client.

### 5.3 Auth

- Static bearer header: simplest, supported by connectors. No expiry, no rotation, typed into a
  third-party dialog. Rejected for claude.ai; acceptable only as a scoped, expiring personal
  token for the CLI.
- OAuth 2.1, own minimal authorization server in the app: authorization code + PKCE + rotating
  refresh, single user, login by the existing session + passkey step-up. About 4 endpoints and
  3 tables.
- External identity provider: a new dependency and a new trust anchor for a single-user app.
  Rejected.

Client registration, leaning: support CIMD for exactly the two Claude client ids (pinned
allowlist; metadata fetched from `claude.ai` only, or not fetched at all), plus owner-created
pre-registered clients. No DCR.

CLI auth, leaning: loopback redirect + PKCE (RFC 8252) with the same server; token in the OS
keychain. For a sandboxed agent: an owner-created token with read-only scope and an expiry,
injected by the sandbox proxy, never placed in the agent's environment. No device grant
(phishing).

### 5.4 Scopes (draft)

`mail.search` (metadata + excerpt), `mail.read` (bodies), `mail.attachments`, `drafts.write`,
`send.request` (held send), `organize.write` (labels, to-do, projects, container move),
`contacts.read`, `calendar.read`, `calendar.write`. Not offered: direct send, delete, rules,
settings, export. A grant = client + scopes + expiry + optional limits, shown at `/security`.

### 5.5 Human confirmation for send

- In-chat elicitation: not available on every surface, and the confirming channel is the one
  the injection controls. Advice only.
- Held outbox row released in the web app: independent channel, works with every client.
  Needs a real `held` state (migration 041), a "Waiting for you" list, and a push notification.

Leaning: held rows as the only path. The approval view shows recipients, From, subject, full
body and attachments as they will be sent, and marks recipients that never got mail from the
owner.

### 5.6 MCP implementation

Leaning: hand-written JSON-RPC endpoint (POST only, JSON answers, no SSE, both protocol eras).
Check `rmcp` in round 2 (dependency count, licenses, axum 0.8 fit); take it only if it is light.

## 6. Open questions (with leaning)

- Q1. Is read access to all mail acceptable for a cloud agent at all? Leaning: yes, opt-in per
  grant, with the T5 filters on by default and a visible audit page.
- Q2. Should a later scope allow direct send to an allowlist (own addresses, thread
  participants)? Leaning: not in the first version. Decide after audit data exists.
- Q3. Agent drafts and the Gmail Drafts mirror: export or not? Leaning: do not export until the
  owner opens the draft (mark `origin = agent`).
- Q4. Does `GET thread` by an agent mark mail read? Leaning: no; a separate `organize.write`
  tool does.
- Q5. Refresh token lifetime. Leaning: 30 d absolute, 7 d idle (same as sessions); access 10 min.
- Q6. Host: `mail.kaihuman.com/mcp` through the Pages Function, or a second hostname? Leaning:
  same host and proxy (the metadata `resource` must equal the typed URL; the proxy must pass
  `Authorization` and `WWW-Authenticate` unchanged; verify in round 2). A second hostname gives
  cookie isolation for free and is the fallback.
- Q7. IP allowlist for `/mcp` to Anthropic's ranges at the Pages Function? Leaning: yes as a
  second layer for claude.ai grants (per grant setting), never the only control; the CLI needs
  other addresses.
- Q8. Does the consent step need a passkey when no passkey is enrolled? Leaning: refuse to
  create grants without a passkey.
- Q9. Calendar in the first version? Leaning: read only; write (no attendees) later.
- Q10. How to give the model the trust facts (sender known, first contact, authentication)?
  Auth-Results is not stored (project notes, v8-b). Leaning: `known_sender`, `first_contact`,
  `bulk` from `sender_stats`; no DKIM claim.
- Q11. Deploy restarts drop requests for ~15-30 s. Leaning: accept; clients retry; idempotency
  keys cover writes.
- Q12. Elicitation as an extra in-chat preview of a held send? Leaning: later, optional, never
  required.

## 7. Next round

Round 2: evaluate the options against the threat table, read `rmcp` and the Pages Function,
decide Q1-Q12, fix the tool list with per-tool scope, limits and result shape, the table
layout (grants, tokens, codes, audit, held sends; migration 041+), and the test plan (fake OAuth
client, injection corpus for the text pipeline).
