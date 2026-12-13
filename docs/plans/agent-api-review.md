# Agent API: final security review

Date 2026-12-13, branch `claude/magical-wozniak-8vm94l` (WP-A..D merged). Method: three parallel
read-only reviewers (auth / OAuth / admin; tools / injection / owner send; CLI / owner UI), then each
finding reproduced with a failing test before the fix. Threat model: `agent-api-r1.md`, `r2.md`.

## Checklist (plan section 6)

| # | Item | Verdict |
|---|------|---------|
| 1 | Route table: public / session / agent disjoint, no path takes both credentials | pass (`web::router_with_mcp`; `tests/agent_router.rs`) |
| 2 | One inbound `Authorization` reader | pass (`agent::auth::bearer`; `oauth::token` only refuses the header) |
| 3 | `agent/` imports no `web::` / `outbox::` / `sender::` / `reqwest` | partial: tool layer (`mcp`, `ops*`, `shape`, `drafts`) is clean (`agent_files_import_no_send_path`); `oauth.rs` / `auth.rs` / `tokens.rs` use `web::AppState`, `web::session`, `notify_routes` (consent is a session page). No send path. Accepted |
| 4 | RFC 9700: S256 only, exact redirect, `iss`, code single use + binding, refresh rotation + reuse, no implicit / password, no token in URL, `no-store` | pass |
| 5 | MCP MUSTs: audience, `WWW-Authenticate` `resource_metadata`, no passthrough, Origin, header / body agreement | pass |
| 6 | State-changing web routes under `guard`, `full` session, step-up per section 3 | pass |
| 7 | Secrets: DB scan test, no token in DEBUG logs, audit rows hold no body | pass (`no_code_secret_or_request_id_in_db_or_debug_logs`, `no_token_in_debug_logs`) |
| 8 | Injection corpus green + 3 reviewer mails | pass after fix F3 (`sec26`-`sec28`) |
| 9 | Limits / pause by hand on mock demo; 500-call loop vs UI list <= 50 ms | limits / pause covered by tests + `web/e2e/agents.mjs`; the 500-call timing was not re-measured here (open) |
| 10 | `deny` green, `cargo tree -i openssl` empty, no new `server` crate | pass (no dependency change in this review) |
| 11 | Kill switch drill on production with a 1-day personal token | open: owner step (needs production) |
| 12 | r2 residual risks in `docs/workflow-api.md` | done: "Known limits (Agent API)" |

## Findings fixed (test first)

- **F1 high: hidden quote of withheld mail.** `save_draft {thread}` accepted any live thread; the
  agent composer shows no quote box, but `POST /send` with an empty `quote` appended the thread's
  latest message (e.g. a sign-in code) under the agent's text. A hostile or injected agent could
  exfiltrate withheld mail through the owner's Send. Fix: `save_draft` refuses security
  (`withheld_thread`) and Screener (`screener_thread`) threads (`agent/drafts.rs`); `/send` with an
  `agent_draft` quotes nothing unless the form names a quote (`compose.rs::quote_choice`). Tests:
  `agent_drafts.rs::save_draft_refuses_withheld_and_screener_threads`,
  `agent_owner.rs::agent_reply_draft_sends_no_hidden_quote`.
- **F2 medium: consent hand-back blocked by CSP.** Global `form-action 'self'` applies to the 303
  after Allow / Deny, so Chrome would stop the redirect to the agent (pairing broken). Fix: the
  consent page sends `form-action 'self' <registered redirect origin>` (`oauth::with_form_target`,
  origin parser refuses `; , ' " @` and spaces). Tests: CSP assert in
  `signed_out_owner_resumes_after_login_through_the_index`; e2e "Deny returns to the redirect URI".
- **F3 medium: pair-grouped codes not withheld.** `Ihr Anmeldecode lautet 55 81 20` from a machine
  sender passed as normal mail. Fix: `withhold::NUM` also reads `12 34 56` (space pairs only;
  dashed pairs stay dates). Corpus mails `sec26` (injection + code), `sec27` (zero-width subject),
  `sec28` (spaced pairs).
- **F4 low: refresh ignored network class and suspension.** A stolen refresh token + client secret
  could rotate from any IP (and trip reuse detection against the owner); a suspended grant kept
  rotating. Fix: `/oauth/token` checks the client's network class; `tokens::refresh` refuses a
  suspended grant before rotation (token kept). Test `refresh_checks_network_class_and_suspension`.
- **F5 low: CLI `escape` missed U+061C** (Arabic letter mark, bidi). Fixed + unit test.

## Residual risks (not fixed)

- Low: `/oauth/token` shares 4 slots with metadata and reads the body inside a slot; slow bodies
  can delay refreshes (availability). Next: own limit + body read timeout.
- Low: one `GET /oauth/authorize` with a known client id spends the pairing window (owner presses
  Connect again; no access).
- Low (functional): an owner edit adopts an agent draft (`origin` cleared, by design), but the
  palette entry then opens an empty composer (`compose.rs::draft_key` drops `agent:` keys).
- Known open items: rate buckets in memory, offset cursors, search page scans <= 600 hits,
  `search_mail` ~54 ms near its 60 ms budget, `[truncated]` mark past the cap, no colour-contrast
  hidden-text detection. All in `docs/workflow-api.md`, "Known limits (Agent API)".
- r2 risks 1-10 unchanged (bearer without sender constraint, TLS at Cloudflare, injected agent can
  lie, approval fatigue, heuristic detection, unverified From, compromised senders, own OAuth code,
  organize can hide mail, password gate).

## Runs

5 CI steps and `web/e2e/agents.mjs` (35 checks, fresh mock demo) green on the final commit.
