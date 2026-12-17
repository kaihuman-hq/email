# Agent API: final analysis and implementation plan

Base: `agent-api-r1.md` (facts, threats), `agent-api-r2.md` (holes V1-V14, decisions D1-D14, Q1-Q12).
Round 3, 2026-12-13. This file is the contract for the work sessions. Where it differs from r2, this file wins.

## 1. Final pass

### 1.1 r2 holes against the code

| # | State | Control (WP) |
|---|---|---|
| V1 | Confirmed (`guard.rs:37-57`; layers `web/mod.rs:191-205`). | Agent subtree outside `guard` / `require_auth`, behind `headers` + `proxy_secret` (A). |
| V2 | Open by design. | Pairing window + client secret + step-up (A). |
| V3, V4 | Confirmed. | Pre-registered clients only. No DCR, no CIMD (A). |
| V5 | Confirmed (`proxy-core.ts::cleanHeaders` strips `x-forwarded-*` only). | Function sets `x-client-ip`. Backend reads it only after the proxy check (A). |
| V6 | Confirmed (`web/mod.rs:165-178`, warn only). | `agent.enabled` + no proxy secret = start refused (A). |
| V7 | Confirmed (`gmail_drafts::due` reads every `drafts` row). | `due` skips `origin = 'agent'` (C). |
| V8 | Confirmed (`move_routes.rs:145`). | `ops` calls `db` functions only and never the rule path. No mute (C). |
| V9 | Confirmed. | Own concurrency 4, 20 s, buckets, no attachment bytes (A, B, C). |
| V10 | Confirmed. | Refresh leeway, section 2.3 (A). |
| V11 | Decided. | MCP only. The CLI is an MCP client (D). |
| V12 | Decided. | Withheld classes, links stripped (B). |
| V13 | **Closed, no work.** `password_login` (`auth_routes.rs:555`) has a lockout (`pw_fail_get` / `pw_fail_record`) and a single-use `pre:` ticket. | A adds one regression test. |
| V14 | **Closed by a design change**, section 1.2 item 1. | No agent row enters `outbox` (C). |

### 1.2 Changes to r2 (scope cut, less risk)

1. **No `held` outbox status (replaces D7, part of D14).** `outbox.rs:380` and `set_status` write `status` without a guard on the old value. Each present and future outbox query is then a possible release path. New rule: `request_send` only sets `send_requested_at` on the agent draft. The owner opens that draft in the normal composer and presses Send. The only send path stays `POST /send` with a session cookie under `guard`. No release handler exists. `compose::send` is not refactored.
2. **No Bcc in `save_draft`.** To and Cc only. Hidden recipients have no value for an agent.
3. **No public OAuth client.** One client kind: confidential, with secret. Redirects per client are an exact list. Each entry is `https://claude.ai/api/mcp/auth_callback`, `https://claude.com/api/mcp/auth_callback`, or `http://localhost:<fixed port>/callback` (Claude Code, `--callback-port`). No "any port" rule.
4. **CLI uses a personal token only.** No loopback flow, no keychain crate, no device grant. Token file must have mode 0600.
5. **No per-token CIDR.** Network class is `anthropic` or `any`. `anthropic` reads `[agent] anthropic_cidrs`. An empty list refuses all calls. The CIDR match is hand-written on `std::net` (no `ipnet` direct dependency).
6. **No NFC step** (needs a new crate). The text pipeline removes characters, it does not normalize.
7. **No undo links on the audit page.** The owner undoes in the app. The log gives thread ids.
8. **Push stays payload-less.** Agent events show in `/notify/pending` and in the bell.
9. **Fresh step-up = 120 s**, computed as `stepup_until - 600 >= now - 120` (no new column).

### 1.3 Kept as decided

D1, D2, D4 (with 2.3), D5, D6 (without Bcc), D8, D9 (without NFC), D10, D11, D12 (without undo), Q1-Q12. All residual risks of r2 section 5 stay, except item 10 (closed).

## 2. Contracts (frozen; a WP that needs a change stops and reports)

### 2.1 `server/src/agent/contract.rs`

A and C both add this file with the same bytes. `lib.rs` gets `pub mod agent;`. `agent/mod.rs` holds only `pub mod` lines (union at merge).

```rust
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Scope { MailSearch, MailRead, ContactsRead, CalendarRead, DraftsWrite, SendRequest, OrganizeWrite }
impl Scope { pub fn name(self) -> &'static str; pub fn parse(s: &str) -> Option<Scope>; }  // "mail.search" ...
#[derive(Clone, Debug)]
pub struct Grant {            // request extension, inserted only by agent::auth::bearer
    pub id: String,           // 16 hex chars, also the draft key part
    pub client_name: String,
    pub scopes: Vec<Scope>,
    pub expires_at: i64,
    pub personal: bool,
    pub ip: Option<std::net::IpAddr>,
}
pub struct AuditRow<'a> { pub grant: &'a str, pub ip: Option<std::net::IpAddr>, pub event: &'a str,
    pub args: &'a str, pub result: &'a str, pub items: i64, pub bytes: i64 }
```

- A provides `agent::audit::write(conn, &AuditRow, now) -> DbResult<()>` and `agent::auth::agent_router(mcp: Router<AppState>) -> Router<AppState>`. C provides `agent::mcp::router()`. C tests insert `Extension(Grant)` with a test layer. Until A merges, C has a 5-line `audit` stub behind `#[cfg(test)]`.
- B provides (pure, no `AppState`): `shape::Shaper::new(nonce) -> Shaper`, `.mail(&str) -> String` (marked block), `shape::clean(text_or_html, is_html, cap) -> String`, `withhold::class(sender, subject, body_head, bulk, container) -> Option<&'static str>`, `limits::Buckets::take(grant, Class, now) -> Result<(), u64 /* retry_after */>`, `limits::Strikes`.

### 2.2 Storage

Migration **041** (A), tables only:
- `oauth_clients(id PK, name, secret_hash, redirects JSON, net, created_at, connect_until, disabled)`
- `oauth_requests(id_hash PK, client_id, redirect_uri, scopes, challenge, state, resource, expires_at, session_hash)`
- `oauth_codes(hash PK, grant_id, client_id, redirect_uri, challenge, resource, expires_at, used_at)`
- `agent_grants(id PK, client_id NULL, personal, name, scopes, net, created_at, expires_at, last_used_at, revoked_at, suspended_at)`
- `agent_tokens(hash PK, grant_id, kind 'a'|'r'|'p', expires_at, parent_hash, used_at)`; index on `grant_id`
- `agent_audit(id PK, at, grant_id, ip, event, args, result, items, bytes)`; index on `(at)`, `(grant_id, at)`
- `app_kv['agents_paused']` (no table).

Migration **042** (C): `ALTER TABLE drafts ADD origin TEXT NOT NULL DEFAULT ''`, `grant_id TEXT`, `send_requested_at INTEGER`; `agent_idem(grant_id, key, tool, args_hash, result, at, PK(grant_id, key))`; `agent_day(grant_id, day, class, n, PK(grant_id, day, class))`.

Each session must check `db::migrate` first. If 041 / 042 are taken, use the next free numbers and say so.

### 2.3 State machines

- **Code:** 60 s, single use, bound to client + redirect + challenge (S256) + resource. A second use revokes the grant.
- **Refresh:** use marks `used_at` and makes successor pair S1. A second use within 30 s makes S2 (one time). The first refresh of S1 or S2 revokes the other. Any other reuse revokes the grant, writes audit, rings push. Idle 7 d. Grant life 1 / 7 / 30 d.
- **Agent draft:** `agent` -> (owner `PUT /drafts/{key}` or `/send`) -> owner draft (`origin = ''`, `send_requested_at` cleared, Gmail mirror allowed). `request_send` works only while `origin = 'agent'` and the grant matches.
- **Grant:** live -> suspended (20 refused calls in 10 min; owner resumes with step-up) -> revoked (final). Paused is global.

### 2.4 Metadata documents (A, constants built from `base_url`)

- `/.well-known/oauth-protected-resource` and `/.well-known/oauth-protected-resource/mcp`: `resource` = `{base}/mcp`, `authorization_servers` = `[{base}]`, `scopes_supported`, `bearer_methods_supported` = `["header"]`.
- `/.well-known/oauth-authorization-server`: `issuer`, the two endpoints, `response_types_supported` = `["code"]`, `grant_types_supported` = `["authorization_code","refresh_token"]`, `code_challenge_methods_supported` = `["S256"]`, `token_endpoint_auth_methods_supported` = `["client_secret_post"]`, `authorization_response_iss_parameter_supported` = true, `scopes_supported` (with `offline_access`). No `registration_endpoint`, no CIMD flag.

## 3. Work packages

No new server dependency in any WP (`ring`, `serde_json`, `axum`, `base64` cover all). `cargo tree -i openssl` stays empty. Each WP runs the five CI steps of `AGENTS.md` and writes the security tests first (failing), then the code.

| WP | Branch | Model | Starts | Migration |
|---|---|---|---|---|
| A auth, edge, admin | `claude/agent-wp-a` | opus | now | 041 |
| B shaping, withhold, limits | `claude/agent-wp-b` | opus | now | none |
| C MCP endpoint, tools, owner UI | `claude/agent-wp-c` | sonnet, opus review | after B merged | 042 |
| D CLI, demo, e2e, docs | `claude/agent-wp-d` | sonnet | now (CLI), docs last | none |

Merge order: **B, A, C, D**, then the review session (section 6).

### WP-A: OAuth server, tokens, edge, admin page (opus)

Files (new): `server/src/agent/{mod,contract,auth,oauth,tokens,clients,audit,net,pause}.rs`, `server/src/db/agent_auth.rs`, `server/src/web/agent_admin.rs` (+ `agent_admin_templates.rs`), `web/src/agents.css`, migration 041, tests `server/tests/agent_{oauth,tokens,router,edge,admin}.rs`.
Files (changed, small): `web/mod.rs` (mount the subtree, start check), `web/auth.rs::is_public` (no change expected; test pins it), `config.rs` (`[agent] enabled, anthropic_cidrs`), `security_routes.rs` (link; "Revoke all sessions" also pauses), `web/src/proxy-core.ts` + its test (`x-client-ip`), `notify_routes.rs` (pending items from audit events).

Scope:
- Router: `agent_router` = `/mcp`, `/oauth/token`, `/.well-known/oauth-*`. Layers: `headers`, `proxy_secret`, body cap (256 KB, token 16 KB), concurrency 4, timeout 20 s, `bearer` on `/mcp` only. With `enabled = false` the subtree is not mounted (404).
- `/oauth/authorize` (GET), `/oauth/resume` (GET), `/oauth/consent` (POST): normal web stack. Consent page per D3. Error page, never a redirect, on a bad client or redirect.
- Tokens per D4 and 2.3. Personal tokens at `/security/agents` (step-up, read scopes + `drafts.write`, shown once).
- `/security/agents`: clients (create, "Connect" = 10 min window, disable), grants (scopes, expiry, last use, net, revoke, resume), Pause / Revoke all, log with filters (grant, event, day). Sidebar link under Security. Mock: seed one client, one grant, 30 log rows.
- `bearer`: header only, SHA-256 lookup, one 401 text, `net` check, pause check (503), `last_used_at`, inserts `Grant`.

Security tests (first):
1. Bearer on any web route (`/`, `/send`, `/drafts/new`, `/security`) = same answer as no credential. A cookie on `/mcp` = 401.
2. `/mcp` and `/oauth/token` without the proxy header = 404. `x-client-ip` without it is never read.
3. Token in query (`?access_token=`) = 400, even with a valid header. Any `Origin` on `/mcp` = 403. GET `/mcp` = 405.
4. `authorize`: no window = refused; window used once = second refused; unknown client, redirect mismatch (prefix, case, extra slash, port, userinfo, fragment) = error page with no `Location`; `plain` or missing challenge = refused; `resource` mismatch = `invalid_target`; `response_type != code` refused.
5. Consent POST: no session, `enrol` session, stale step-up (121 s), cross-site (`Sec-Fetch-Site: cross-site`), replayed request id, request id of another session, scope not in the request, ticked scope outside the allowed set = all refused; deny = `access_denied` redirect with `iss`.
6. Token endpoint: wrong secret, secret of another client, code of another client, wrong verifier, wrong redirect, wrong resource, expired code (61 s), code used twice (second = `invalid_grant` + grant revoked), JSON body refused, rate gate (2 in 1 s = 429), `Cache-Control: no-store` on every answer.
7. Refresh: rotation; old token within 30 s = one S2; third use = revoke; reuse after 30 s = revoke + audit + push; S1 refresh kills S2; idle 7 d; grant end; scope can only shrink.
8. Access token: expired (601 s), revoked grant, suspended, paused (503), wrong net (IP outside CIDR, IP absent), personal token asking a scope it cannot hold = refused at creation.
9. Storage: no raw token or secret in any table (scan the test database for the issued strings). Tracing at DEBUG contains no token (capture test).
10. Start: `enabled` + no proxy secret = `router()` returns the error. Password lockout regression (V13).
11. `proxy-core.test.ts`: inbound `x-client-ip` is dropped, then set from `cf-connecting-ip`.

Acceptance: all above green; a scripted full flow (authorize, consent, token, refresh x3, revoke) passes; mock screens `docs/design/agents/a-*.png`.

### WP-B: result shaping, withheld mail, limits (opus)

Files (new only): `server/src/agent/{shape,withhold,limits}.rs`, `server/tests/agent_shape.rs`, corpus `server/tests/agent_corpus/*.{eml,txt,html}` (>= 40 cases, EN + DE). Adds `pub mod` lines to `agent/mod.rs` (creates it if absent).

Scope: D9 pipeline (hidden elements out via the existing `ammonia` / html tree used by `parse.rs`; no new crate), control / tag / zero-width / bidi characters out, URLs to `[link: host]` (also bare `www.`, `mailto:`, IP hosts, punycode shown as is), caps with a truncation mark, nonce markers (128-bit, hex), D10 classes, D11 buckets + strike counter (pure, clock passed in).

Security tests (first):
1. Marker: mail text that contains a marker look-alike or the nonce of another response cannot close the block (the nonce is new per call; look-alike prefix is escaped).
2. Hidden text: `display:none`, `visibility:hidden`, `font-size:0`, `opacity:0`, `hidden`, `aria-hidden`, off-screen position, HTML comments, `<title>`, `alt` text = not in the output. White-on-white stays (documented residual).
3. Characters: U+E0000-E007F, U+200B-200F, U+202A-202E, U+2066-2069, U+FEFF, C0 / C1 = removed in subject, sender name, file name and body.
4. URLs: no `http`, `https`, `data:`, `javascript:` string survives in any field; query strings and paths never show; markdown image / link syntax is broken up.
5. Withheld: 25 reset / code / sign-in mails (EN + DE, banks, Google, GitHub, Apple) = `security`; 15 normal mails with numbers (invoice, order, date) = not withheld; Screener container = `screener`.
6. Caps: 20,000 / 60,000 chars exact at the boundary, cut on a char boundary.
7. Limits: every class of D11 at limit and limit + 1; refill; 20 strikes in 10 min = suspend signal; two grants do not share a bucket.
8. Property test (plain loop, no new crate): random bytes in, output never contains a marker, a URL scheme or a removed code point.

Acceptance: tests green; `shape::clean` on a 1 MB body < 50 ms in release (bench line in the test, printed).

### WP-C: MCP endpoint, tools, agent drafts, owner UI (sonnet; opus reviews before merge)

Files (new): `server/src/agent/{mcp,ops,ops_read,ops_write,drafts,idem}.rs`, `server/src/db/agent_data.rs`, migration 042, `web/src/islands/agent-draft.ts` (chunk), `web/src/agent-draft.css`, tests `server/tests/agent_{mcp,tools,drafts,scope}.rs`, e2e `web/e2e/agent-draft.mjs`.
Files (changed, small): `db/gmail_drafts.rs::due` (`AND d.origin != 'agent'`), `db/drafts.rs` (`put` from the web clears `origin` / `send_requested_at`), `draft_routes.rs` (list shows agent drafts), `web/compose.rs` (`/compose?draft=agent:..` opens the form; no change to `send`), `reply_templates.rs` / `templates.rs` (banner slot), `thread_state::parked_counts` + sidebar ("Agent drafts", only when non-zero), `notify_routes.rs`.

Scope:
- `mcp.rs`: D2 codec. Tool list, names, descriptions and JSON schemas are constants. Unknown argument = error (`deny_unknown_fields`).
- `ops`: one function per tool of D6. Order in each: scope check, limit, idempotency (writes), work through `db::*` functions, shape, audit insert (failure = call fails), answer. `ops` imports nothing from `web::*`.
- Reads never mark read. Trash, spam, `in:trash`, `in:spam`, `in:anywhere` refused. Withheld rows give metadata + `withheld`. `get_thread`: newest 8, attachment name / type / size only.
- Writes: `set_labels` (existing user labels, not `is_app_label`, not `Projects/*`), `move_thread` (five containers, through `apply_container` without a rule), `set_todo`, `mark_read`, `set_project` (existing), each <= 20 threads, mirrored through `imap_queue` in one transaction.
- Drafts: key `agent:<grant id>:<n>`, max 50, body <= 64 KB plain text, To / Cc must parse as addresses, From = identity the thread was addressed to, else default (the agent cannot choose). `request_send` sets the flag (10 pending, 10 / h, 30 / day) and answers `held, waits for the owner`.
- Owner UI: composer banner "Written by <client> · send requested" with To / Cc expanded, first-contact recipients marked (`contacts`: never sent to), and Send disabled until each marked recipient is ticked (`send-check.ts` hook). Palette "Agent drafts…". No bulk action.

Security tests (first):
1. Scope matrix: each tool x each scope set; a missing scope = 403 `insufficient_scope` body, nothing written, audit row `refused`. A personal grant never reaches `request_send` or organize tools.
2. Draft isolation: grant X cannot list, get, change or delete drafts of grant Y or of the owner (`new`, `<thrid>`, `resend:*`, `new:*`); keys with `:`, `%`, `..`, 81 chars refused; after owner adoption the agent gets "not found".
3. No send path: after every tool with every argument shape, `SELECT count(*) FROM outbox` is unchanged (asserted in a helper that all write tests call). A grep test pins that `agent/` has no `outbox::` and no `web::` import.
4. Gmail: an agent draft is never in `gmail_drafts::due`; after adoption it is.
5. Concealment: no tool reaches trash, spam, mute, snooze, rules, sender decisions; `move_thread` leaves `smart_rules` and `rules` row counts unchanged; `set_labels` with `Muted`, `Snoozed`, `To do`, `c/x`, `Projects/x`, a new name = refused.
6. Injection in arguments: SQL metacharacters, FTS operators (`"`, `*`, `NEAR`, `:`), 10,000-char query, NUL, CRLF in subject / addresses (header injection: refused), address with display-name tricks (`a@b.c, d@e.f`, `<x@y>` twice, comments) = one address or refused.
7. Protocol: batch array, header / body mismatch (400), unknown method (-32601), body 256 KB + 1, deep JSON nesting (128), duplicate keys, wrong `jsonrpc`, notification with id, 21 threads.
8. Idempotency: same `idem` + same args = same result, one write; same `idem` + other args = error; no `idem` on a write = error.
9. Leakage: no result contains `headers_json`, env names, `app_kv` values, unsubscribe URL, iCal URL, a full URL or HTML (scan all tool outputs of the demo data set).
10. Audit: each call has exactly one row; with a failing insert (closed table in the test) the tool call fails and writes nothing.
11. e2e: banner shows; Send stays disabled until the new recipient is ticked; an edit makes it a normal draft.

Acceptance: tests green; `tools/list` + each tool work through the real stack after A merges (one test file with a real token); `bench_db` line: `search_mail` < 60 ms, `get_thread` < 30 ms at 60k threads.

### WP-D: CLI, demo, e2e, docs (sonnet)

Files (new): `crates/email-cli/` (binary `email-agent`, `publish = false`), `crates/email-cli/tests/fake_mcp.rs` (local fake server), `server/examples/demo/agents.rs`, `web/e2e/agents.mjs`, docs.
Dependencies (exact pins, already in `Cargo.lock`, licenses in the allow list): `reqwest =0.13.5` (rustls, json), `serde_json =1.0.157`, `tokio =1.54.1` (`rt`, `macros`), `serde`. No `clap` (hand-written argument parse), no keychain crate. Run `node scripts/licenses.mjs` and `node scripts/agents-index.mjs`.

Scope: commands `whoami`, `search`, `list`, `thread`, `contacts`, `events`, `draft save|list|get|rm`, `tools` (raw list), `call <tool> <json>`; `--json`; `EMAIL_AGENT_URL` (https only, except loopback), `EMAIL_AGENT_TOKEN_FILE` (mode 0600 checked, else exit 2). The token is never an argument, never an env value, never printed. Mail text prints with control characters escaped. `DEMO_AGENT=1` in the mock demo mounts the subtree with a fixed test token.

Tests (security first): token file mode 0644 refused; `http://` non-loopback refused; redirect answers are not followed (no token to another host); token absent from `--help`, errors, debug output; 401 / 403 / 429 / 503 map to exit codes 3 / 4 / 5 / 6 with fixed texts; terminal escape sequences in mail text are escaped; a 10 MB answer is refused.

Docs (last, after C merges): `docs/workflow-api.md` ("Agent API": endpoint, tools, scopes, limits, errors), `docs/agents/project.md` (one note block), `docs/deploy.md` ("Agent access": config, connector steps, CLI), `docs/security/owner-steps.md` ("Agent API", section 5), `system.toml` (no new secret; note it), changelog fragment.

Acceptance: `email-agent whoami` and `search` work against the mock demo; e2e `agents.mjs` passes on a fresh demo.

## 4. File overlap

| File | WPs | Rule |
|---|---|---|
| `agent/mod.rs`, `agent/contract.rs`, `lib.rs` | A, B, C | Same bytes / `pub mod` lines only. |
| `notify_routes.rs` | A, C | A adds the function `agent_pending`. C only calls it. |
| `web/mod.rs` | A | C's router is mounted by A's `agent_router(mcp::router())` at merge (one line). |
| `docs/*` | D | Other WPs write notes in their PR text, not in docs. |

## 5. Owner steps (go to `docs/security/owner-steps.md`)

1. Deploy the Pages Function change first. Make sure that `PROXY_SECRET` is set in Pages and in Fly.
2. Cloudflare: add a rule that skips bot challenges for `/mcp`, `/oauth/token`, `/.well-known/oauth-*`. Do a test with `curl` from outside.
3. Config: `[agent] enabled = true`, `anthropic_cidrs = [...]` (copy the published Anthropic ranges). Apply with `fly secrets set -a kaihuman-email EMAIL_CONFIG_TOML="$(cat config.toml)"`. No new secret exists.
4. Make sure that a passkey exists. Open `/security/agents`. Create a client. Copy the id and the secret (shown once).
5. In Claude: add a custom connector, URL `https://mail.kaihuman.com/mcp`, with the id and the secret. Press "Connect" in the app, then connect in Claude within 10 minutes. Tick only the scopes you need.
6. Drill: call `whoami`, press Pause (calls answer 503), resume, revoke the grant (calls answer 401).
7. Headless agent: create a personal token, write it to a file with mode 0600, set `EMAIL_AGENT_TOKEN_FILE`.
8. Read the log each week for the first month. `enabled = false` is the hard stop.

## 6. Final security review (one opus session after the merge, before `enabled = true` in production)

- [ ] Route table dump: each path is in exactly one of {public, session, agent}. No path accepts both credentials.
- [ ] `grep -rn "Authorization" server/src`: one inbound reader (`agent::auth::bearer`).
- [ ] `agent/` imports no `web::`, no `outbox::`, no `sender::`, no `reqwest`. No tool argument is a URL or a path.
- [ ] RFC 9700 list: PKCE S256 only, exact redirect match, `iss`, code single use + binding, refresh rotation + reuse detection, no implicit, no password grant, no token in a URL, `no-store`.
- [ ] MCP spec MUSTs: audience check, `WWW-Authenticate` with `resource_metadata`, no token passthrough, Origin rule, header / body agreement.
- [ ] Each state-changing web route added (consent, clients, pause, revoke, personal token) is under `guard`, needs a `full` session, and needs step-up where section 3 says so.
- [ ] Secrets: database scan test present; no token in logs at DEBUG; audit rows hold no body text.
- [ ] Injection corpus green; three new hostile mails written by the reviewer pass the pipeline.
- [ ] Limits and pause checked by hand on the mock demo; an agent loop of 500 calls does not delay a UI list load by more than 50 ms.
- [ ] `node scripts/deny.mjs` green; `cargo tree -i openssl` empty; `Cargo.lock` diff has no new crate for `server`.
- [ ] Kill switch drill done on production with a personal token of 1 day life, then revoked.
- [ ] r2 residual risks 1-9 copied into `docs/workflow-api.md` ("Agent API", "Known limits").

## 7. Not in v1 (do not add)

Direct send, attachments, Bcc, calendar write, DCR / CIMD, public clients, DPoP, elicitation, resources / prompts / SSE, REST API, rule or sender tools, label / project create, DMARC verdict storage (own work package later; it turns `from_verified` on).
