# Security audit, round 3: final pass and implementation plan

Date: 2026-12-06. Base: `round1-findings.md`, `round2-analysis.md`. No code changed in this round.
Checked for this round: `auth.rs`, `web/mod.rs`, `web/functions/[[path]].ts`, `_routes.json`, the three
`deploy-*.yml`, `Dockerfile`, `fly.toml`, `.splice/lock.toml`, crates.io metadata for WebAuthn crates.
Not run: any build with the new dependencies, browser tests, live tests.

## 1. Changes to round 2 decisions

| # | R2 said | R3 decision | why |
|---|---|---|---|
| D1 | Global limiter: 5 failures, backoff to 15 min | No lockout counter on anything an anonymous client can reach. Legacy token login: 1 attempt / s global (queue of 1, else 429). Passkey stage: no counter (unforgeable, cheap). Password stage: 5 failures then backoff, but it is only reachable after a valid passkey assertion. | A global lockout lets anyone lock the owner out for ever with a `curl` loop. |
| D2 | Migration: "sessions + password first" | No password-only phase. Phase 1 keeps `APP_TOKEN` login on top of real sessions. Password + passkeys are enrolled while logged in. Token login dies only when the owner removes the `APP_TOKEN` Fly secret. | A password-only login is weaker than the 256-bit token and needs D1's lockout. Rollback is one `fly secrets set`. |
| D3 | `SameSite=Strict` | `SameSite=Lax` + `__Host-` + request guard (WS-B). | Strict does nothing against `*.kaihuman.com` siblings (same site), and can drop the cookie on the `/github/callback` redirect chain. The guard covers both. |
| D4 | `Sec-Fetch-Site` / `Origin` check on non-GET | Guard on ALL requests behind auth: allow `Sec-Fetch-Site: same-origin` / `none`; allow other values only for a top-level `GET` navigation (`Sec-Fetch-Mode: navigate`, `Sec-Fetch-Dest: document`); if the header is absent, non-GET needs `Origin == base_url`. Never compare with `Host`. | Behind the Pages proxy `Host` is `kaihuman-email.fly.dev`, so the present `same_origin` Host fallback is wrong. GET guard closes sibling `fetch` reads of fragments and N10 / L2 style GETs. |
| D5 | Passkey re-check for bulk export + GitHub export | Re-check only for: add / remove passkey, change password. | A stolen session reads all mail through normal routes; step-up on export stops nothing. |
| D6 | N1 fix incl. header allowlist | Fix URL build + 400 on foreign origin. Denylist only: drop client `X-Forwarded-*`, `Forwarded`, `X-Proxy-Auth`. | An allowlist will break htmx / SSE / push headers for no gain. |
| D7 | `webauthn-rs` | `webauthn-rs` 0.6 only if `cargo tree -i openssl` and `node scripts/deny.mjs` stay clean (`deny.toml` bans openssl; runtime image has no libssl). crates.io shows 0.6.2 on `crypto-glue`, not verified by a build. Fallback: own verifier with `ring` (already a dependency) + `ciborium`: ES256 + RS256, attestation `none`, about 300 lines. | Gap in R2: older `webauthn-rs` needs OpenSSL. |
| D8 | App CSP unspecified | `default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; connect-src 'self'; worker-src 'self'; manifest-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`. | `srcdoc` frames inherit the parent CSP: mail needs inline styles and, after "Load images", `https:` images. The frame adds its own stricter `<meta>` (X5). `web/index.html:11` has an inline script: move it to a file. |
| D9 | A5 shared secret | Server enforces only when `PROXY_SECRET` is set; `/healthz` is exempt (Fly check). Pages function ships first. | Any other order is an outage. |
| D10 | RP ID `mail.kaihuman.com` | Same, taken from `server.base_url`. Server refuses passkey enrol if `base_url` is not https (loopback excepted). | Prod `base_url` must be right before enrol (owner step). The Fly hostname can then never log in with a passkey; with D9 it is closed anyway. |
| D11 | 256 MB VM | argon2id m=19 MiB, t=2, p=1, `spawn_blocking`, semaphore of 1; only after a valid passkey (D1). Sessions: one indexed SQLite read per request, `last_seen` written at most once per minute. HTTP: 30 s request timeout (SSE exempt), 64 concurrent requests, 16 KiB body on `/login*`. | Keeps peak memory flat; no anonymous path reaches argon2. |
| D12 | Recovery | Two passkeys + `AUTH_ENROLL` break-glass kept. The enrol secret opens ONLY the enrol page, 15 min from process start, single use (hash stored in DB), revokes all sessions. Final fallback: gmail.com (this app is a client, not the store). | Lockout costs comfort, not mail. |

Dropped as noise (not in any workstream): L19 (info), N13 as a code change (accept, see checklist),
device list UI beyond "list + revoke all", L4 (gone with the token), A8 (covered by `__Host-`).

Gaps fixed here: D1, D4 (`Host` compare), D7, D8 (`srcdoc` CSP inheritance), D9 (deploy order), static
assets + `sw.js` are served by Pages itself (`_routes.json` exclude), so they need `web/public/_headers`.
SSE keeps running after a session is revoked: re-check the session on each SSE keep-alive tick.

## 2. Workstreams

Order: **WS-B first** (closes chains 1-3, touches the router once). Then **WS-A, WS-C, WS-D in parallel**.
**WS-E** last. Shared file `server/src/web/mod.rs`: WS-B adds the layers, WS-A only changes `auth::*`
routes, the others do not touch it. One PR per task group; every task: failing test first, then the 5 CI
steps from `AGENTS.md`.

### WS-B: request guard, headers, CSP, proxy (model: sonnet; review of B1 + B4 by opus)

Covers: N1, A4, A5, A6, A9, N6, N7, N8, N9, N10, L2, L3.

| # | task | files | test |
|---|---|---|---|
| B1 | Proxy URL fix (D6): build from `new URL(BACKEND_URL)`, set `.pathname` / `.search`, 400 if origin differs; strip forwarded headers; add `X-Proxy-Auth` from `env.PROXY_SECRET` when set | `web/functions/[[path]].ts`, new `web/src/proxy-core.ts` + `proxy-core.test.ts` (pure target builder) | `//evil.example/`, `/\evil`, `/%2f%2fevil` all map to the backend origin |
| B2 | Request guard (D4) as one middleware in `router()`; remove `same_origin` from GitHub routes; `/github/login` and `/threads/{id}/ai/reply` become POST; do not burn GitHub state on a wrong value | new `server/src/web/guard.rs`, `web/mod.rs`, `github_routes.rs`, `ai_routes.rs`, callers in `web/src/github-export.ts`, `web/src/local-ai/*` or the island that calls ai/reply | new `server/tests/guard.rs`: matrix site x method x mode; existing tests get `Sec-Fetch-Site: same-origin` through one helper `server/tests/common/mod.rs` |
| B3 | Header layer: CSP (D8), HSTS (only when `base_url` is https), `X-Content-Type-Options`, `Referrer-Policy: no-referrer`, COOP `same-origin`, `Cache-Control: no-store` behind auth; move the inline script of `web/index.html`; `web/public/_headers` for Pages-served assets | new `server/src/web/headers.rs`, `web/mod.rs`, `web/index.html`, `web/src/main.ts`, `web/public/_headers` | `server/tests/headers.rs`; Playwright (`channel: 'chromium'`) on mock mode: zero CSP violations on list, thread, quick preview, compose, signatures, load images, service worker registration |
| B4 | Proxy secret (D9): constant-time check of `X-Proxy-Auth` when `PROXY_SECRET` is set, `/healthz` exempt, 404 otherwise | `guard.rs`, `config.rs` (`proxy_secret_env`), `system.toml` | unset = open; set + missing header = 404; `/healthz` = 200 |
| B5 | Limits (D11): timeout, concurrency, small body on `/login*`; `/healthz` returns fixed text; `/` same shell with or without Screener mail | `web/mod.rs`, `routes.rs`, `server/Cargo.toml` (`tower-http` features `timeout`, `limit`; `tower` to dependencies) | slow-body test times out; `/events` stays open |

Acceptance: chain 1 form post returns 403; `curl https://kaihuman-email.fly.dev/` returns 404 after the
owner step; no CSP violation in the Playwright run; all existing tests green.

Owner steps: (1) merge + deploy Pages and server; (2) `openssl rand -hex 32`, set it as Pages secret
`PROXY_SECRET` (`wrangler pages secret put PROXY_SECRET --project-name email-app`), redeploy Pages,
load the app; (3) only then `fly secrets set -a kaihuman-email PROXY_SECRET=<same>`. Rollback:
`fly secrets unset PROXY_SECRET`. (4) Log in once more after B3 (a `Clear-Site-Data: "storage"` is sent
once on the first login after the deploy, for N6).
(5) Notes: the key name is `server.proxy_secret_env` (default `PROXY_SECRET`); B2 allows a cross-site POST
navigation only to `/github/callback`. B5 adds no owner step (`/` now always opens on Needs answer).

### WS-A: sessions, passkey, password (model: opus; second opus review before merge)

Covers: A1, A2, A3, A7, A8, L4. Depends on: WS-B merged (guard + CSP are part of the login page safety).

Phase 1 (A1-A5 below) is safe alone: login stays `APP_TOKEN`. Phase 2 = enrol. Phase 3 = owner removes
the token.

| # | task | files | test |
|---|---|---|---|
| A1 | Migration 017: `sessions(id_hash PK, created, last_seen, expires, label, stepup_until)`, `passkeys(cred_id PK, public_key, alg, sign_count, name, created, last_used)`, `auth_kv(key, value)` (password hash, used enrol hash, throttle state) | `server/migrations/017_auth.sql`, new `server/src/db/auth.rs`, `db/mod.rs` | unit tests in `db/auth.rs` |
| A2 | Sessions: 256-bit id from `ring::rand`, SHA-256 stored, cookie `__Host-mail_session; Secure; HttpOnly; SameSite=Lax; Path=/` (plain name without `Secure` only on loopback http), idle 7 d, absolute 30 d, new id at every login, `POST /logout`, `POST /sessions/revoke-all`; old `mail_session` cookie is ignored and cleared; SSE re-checks | new `server/src/web/session.rs`, `auth.rs` (`require_auth`), `sse.rs`, logout button in `templates.rs` + palette entry in `web/src/` | new `server/tests/auth_sessions.rs`: expiry, rotation, revoke, old cookie rejected |
| A3 | Token login throttle (D1): 1 / s global, 429 otherwise, failure log line without the value; start-up warning (no refusal) if the token is under 32 chars | new `server/src/web/throttle.rs`, `auth.rs` | 20 parallel wrong logins: at most 1 verified per second, a correct one still works after |
| A4 | Decide D7: add the dependency in an empty branch, run `cargo tree -i openssl`, `node scripts/deny.mjs`, `node scripts/licenses.mjs`, a release build in `deploy/Dockerfile`; record the result in `docs/agents/project.md` | `server/Cargo.toml`, `Cargo.lock`, `THIRD_PARTY_LICENSES.md` | CI green, image builds |
| A5 | Password: argon2id (D11), min 14 chars, `POST /auth/password` (needs a session + step-up or enrol mode) | new `server/src/auth/password.rs`, new `server/src/web/auth_routes.rs`, new `auth_templates.rs` | hash round trip, short password refused, semaphore holds |
| A6 | Passkey register + assert: UV required, resident key, RP ID from `base_url` (D10), challenge single use with 5 min life in memory, sign-count regression = reject + log; step-up window 10 min (D5) | new `server/src/auth/passkey.rs`, `auth_routes.rs`, new `web/src/auth.ts` (own entry, loaded on `/login` and `/security` only), `vite.config.ts` | unit tests with a software authenticator (fixed P-256 key): wrong origin, wrong RP ID, replayed challenge, UV flag off, bad signature all fail; Playwright virtual authenticator (CDP `WebAuthn.addVirtualAuthenticator`) for the full flow |
| A7 | Page `/security`: passkeys (add, rename, remove; the last one cannot be removed), password set / change, sessions list + revoke all, state line "Token login: on / off" | `auth_routes.rs`, `auth_templates.rs`, sidebar / palette entry | `server/tests/auth_pages.rs` |
| A8 | Login flow: when at least 1 passkey and a password exist, `/login` shows passkey then password, one generic error; token form shown only while `APP_TOKEN` is set; with `APP_TOKEN` unset and nothing enrolled, `/login` says how to use `AUTH_ENROLL` | `auth.rs`, `templates.rs::login` (move to `auth_templates.rs`) | `auth_sessions.rs`: all four states |
| A9 | Break-glass (D12): `AUTH_ENROLL` | `auth_routes.rs`, `config.rs`, `system.toml`, `docs/deploy.md` ("Login and recovery") | window closes after 15 min, second use refused, sessions revoked |

Acceptance: a copied cookie stops working after logout / revoke; no anonymous request can reach argon2
or change a lockout counter; full login works in Playwright with a virtual authenticator; RSS after
10 logins stays under 120 MB (`fly machine status` or local `ps`).

Owner steps, in this order (each one reversible until the last):
1. Check prod `base_url = "https://mail.kaihuman.com"` in `EMAIL_CONFIG_TOML`.
2. Deploy phase 1; log in with the token as before (a new login is needed once).
3. `/security`: set the password (store it in a password manager), add passkey 1 (this device), add
   passkey 2 (hardware key or phone). Do not use one synced account for both.
4. Private window: log in with passkey + password. Repeat with passkey 2.
5. Keep the token 1-2 weeks. Then `fly secrets unset -a kaihuman-email APP_TOKEN`; log in again.
6. Recovery drill once: `fly secrets set AUTH_ENROLL=$(openssl rand -hex 32)`, open `/auth/enrol`,
   add a passkey, `fly secrets unset AUTH_ENROLL`.
7. Fly, GitHub, Cloudflare accounts: 2FA with a hardware key; they equal mailbox access.

### WS-C: mail content, sanitizer, trust signals (model: sonnet; opus for C1 and C5)

Covers: X1, X2, N3, L17, X3, X4, X5, L12, L13, L14, N2, X7, N12 (own-From part), N4, N11, L15, L16,
L18, N14 (CR/LF part). No dependency on other workstreams; no router changes.

| # | task | files | test |
|---|---|---|---|
| C1 | `render_markdown`: run output through ammonia (allowlist: text formatting, links `http(s)` / `mailto`, lists, `br`, `p`, `blockquote`, `code`, `pre`; no `img`, no `style`); used by preview, stored signature render and outgoing HTML | `server/src/sender/mod.rs`, `signature_routes.rs` | `server/tests/signatures.rs`: `<img onerror>`, `<script>`, `javascript:` link gone in preview, page and built MIME |
| C2 | Images + CSS: `img src` keeps only `cid:` / `data:image/*`, everything else to `data-src`; drop any `style` value with `\`, `url(`, `image-set(`, `@import`; hrefs only `http(s):` / `mailto:` (`UrlRelative::Deny`); render-time pass reuses `parse::block_remote_images` | `server/src/imap/parse.rs`, `web/templates.rs` (`message_doc`, the string replace near 1221) | table test in `parse.rs` with every X3 / X4 / L12 vector from round 1 |
| C3 | Frame CSP `<meta>`: `default-src 'none'; img-src data:; style-src 'unsafe-inline'`; "Load images" rebuilds the frame with `img-src data: https:` through `DOMParser`, not a regex | `web/templates.rs::message_doc`, `web/src/images.ts`, `web/src/images.test.ts` | unit test for the rewrite (`alt="a src=b"`); Playwright: remote image blocked, loads after `i` |
| C4 | GitHub trust: GitHub stack keys and `X-GitHub-Reason` only when `From` is `@github.com` (exact domain) | `server/src/workflow/mod.rs` | `server/tests/stack_keys.rs`: forged `List-ID` from another domain gets no GitHub stack, no Dev label |
| C5 | "Mine" (X7): a message is mine only with Gmail `\Sent` (`X-GM-LABELS`) or a Message-ID in the outbox; forged own `From` goes to the Screener, shows the real address with a "claims to be you" warning chip, does not un-mute | `server/src/imap/sync.rs`, `db/thread_state.rs`, `web/templates.rs` (`row_meta`, `thread_view`) | `sync.rs` tests: forged own From, real sent mail, mail to myself from Gmail web (has `\Sent`) |
| C6 | Double-check (N4): warn on any link host outside the brand set even when a genuine one exists; normalise scheme case, `//host`, `\\host`; remove user-content domains from brand sets | `server/src/web/templates/services.rs` | unit tests next to the existing ones |
| C7 | Address hygiene: strict addr-spec for recipients; strip `;`, `,`, control chars from suggestion names, names only from mail I sent; reject Message-IDs with whitespace / control chars in `In-Reply-To` / `References`; strip CR/LF from RSVP subject | `server/src/web/compose.rs`, `db/contacts.rs`, `sender/mod.rs`, `ics.rs`, `web/src/islands/recipients.ts` | `server/tests/web.rs` + unit tests |
| C8 | Markdown export: fence bodies, escape subject | `server/src/export/markdown.rs` | `server/tests/export.rs` |

Acceptance: chain 2 payload stored before the fix renders inert; every round 1 sanitizer vector is in a
test; chain 4 mail lands in the Screener with a warning.

Owner steps: after C1 deploy, open `/signatures` and re-save each signature (old rows are sanitized at
render, the re-save cleans the stored text). Verify once that Gmail labels mail-to-self with `\Sent`.

### WS-D: deploy, CI, supply chain, container (model: sonnet; owner applies what the guard hook refuses)

Covers: C1, C2, C3, N5, N14 (build context part), L1, L11, L10 (file mode). The three `deploy-*.yml`
are NOT template-owned (`.splice/lock.toml` does not list them), so a normal PR works.

| # | task | files | check |
|---|---|---|---|
| D1 | SHA-pin every action in the three deploy workflows (comment with the tag); `permissions: contents: read`; `persist-credentials: false`; `environment: production`; deploy only after CI passed on that SHA (`workflow_run` of `ci` on `main`, or a `needs` gate) | `.github/workflows/deploy-server.yml`, `deploy-web.yml`, `deploy-landing.yml` | `actionlint`; a script in `scripts/ci-extra.sh` fails on `uses:` without a 40-hex ref |
| D2 | wrangler as an exact devDependency in `web/package.json` + lockfile, run with `pnpm exec wrangler`; pinned flyctl version in `setup-flyctl`; `cargo install --git … --rev <sha> --locked`, cache key includes the rev | same workflows, `web/package.json`, `web/pnpm-lock.yaml` | deploy dry run on a branch with `workflow_dispatch` (owner) |
| D3 | `.dockerignore` (`.git`, `target`, `node_modules`, `docs`, `landing`, `.claude`, `*.md`); base images by `@sha256`; non-root `USER` with a chowned `/data`; DB file mode 600 at open | new `.dockerignore`, `deploy/Dockerfile`, `server/src/db/mod.rs`, `renovate.json` (digest updates) | image builds; app starts on a volume created by root (entry step fixes ownership once, test on a Fly staging machine or local Docker) |
| D4 | `pnpm audit --prod` and `cargo deny check advisories` result visible in CI | `scripts/ci-extra.sh` | CI |

Acceptance: no floating ref runs in a job that holds a deploy secret; `git` metadata is not in the build
context; container runs as non-root and still reads the existing volume.

Owner steps: create GitHub environment `production` (deployment branch `main` only, required reviewer =
owner optional) and move `FLY_API_TOKEN`, `CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_ACCOUNT_ID` into it, delete
the repository-level copies; replace the 1-year Fly token with `fly tokens create deploy -a
kaihuman-email -x 2160h` (90 days, calendar reminder); scope the Cloudflare token to Pages edit on the
two projects only; branch ruleset on `main` (PR + CI required). D3's volume ownership change: take a Fly
volume snapshot first.

### WS-E: actions on attacker input and remaining LOW (model: sonnet). After WS-B and WS-C.

Covers: O1, L9, L8, X6, L5, L6, L7, N12 (unknown sender in a known thread).

| # | task | files | test |
|---|---|---|---|
| E1 | Unsubscribe: confirm shows recipient address / link host + subject; mailto `body` capped at 200 chars and shown; goes through `UNDO_DELAY_SECS` | `server/src/web/compose_extra.rs`, `unsubscribe.rs`, `web/src/islands/compose-extra.ts` | `server/tests/compose_extra.rs` |
| E2 | RSVP: show organizer, warn when it differs from the sender | `server/src/web/ai_routes.rs`, `ai_templates.rs` | `server/tests/ai_routes.rs` |
| E3 | IMAP size caps: fetch `RFC822.SIZE` first; over 25 MB = headers + stub; chunk limited to 32 MB total | `server/src/imap/client.rs`, `imap/sync.rs` | sync test with a fake oversized message |
| E4 | Push endpoint allowlist (FCM, Mozilla, Apple, WNS hosts), no redirects; kaihuman client with timeout and no URL in errors | `server/src/push.rs`, `web/notify_routes.rs`, `kaihuman.rs` | `server/tests/push.rs` |
| E5 | AI: daily call budget in `[ai]`; document the data flow | `server/src/triage/ai.rs`, `config.rs`, `docs/workflow-api.md` | unit test |
| E6 | Unknown sender inside a known thread: "new sender in this conversation" chip, reply quote names the real sender | `server/src/triage/rules.rs`, `web/templates.rs` | `server/tests/workflow.rs` |

## 3. Dependency order

```text
WS-B (B1 alone can ship today) ──> WS-A phase 1 ──> owner enrol ──> owner removes APP_TOKEN
        │
        ├──> WS-C (parallel with WS-A; C1 may go first, no dependency)
        ├──> WS-D (parallel, no code overlap)
        └──> WS-E (after WS-C: shares templates.rs and compose_extra.rs)
```

File overlap to watch: `web/templates.rs` (A2 logout button, C2 / C3 / C5, E6: run in that order, small
diffs); `config.rs` + `system.toml` (B4, A9, E5: append-only); `web/mod.rs` (WS-B only, then A8).
At most 3 agents at once: B, then A + C + D.

## 4. Deferred and accepted risks

- [ ] Accepted: database is plaintext on the Fly volume and in snapshots (L10); Fly account access =
      mailbox access. Mitigation: account 2FA, file mode 600.
- [ ] Accepted: deploy rights (GitHub `main`, Fly, Cloudflare tokens) = mailbox access. Mitigation: WS-D
      and owner 2FA; no code fix exists.
- [ ] Accepted: the Pages function sees every cookie and body (it is the origin). Same trust as above.
- [ ] Accepted: `style-src 'unsafe-inline'` and `img-src https:` in the app CSP (D8), because mail needs
      them; script stays `'self'`.
- [ ] Accepted: "always load images from this sender" keys on a spoofable `From` (N13); cost is one
      tracking pixel. Revisit if `Authentication-Results` gets stored.
- [ ] Accepted: no DKIM / DMARC verdict stored, so Double-check and "mine" use Gmail labels and domains
      only. Deferred: store `Authentication-Results` at ingest (migration, new work, not a fix).
- [ ] Accepted: AI prompt injection can skew suggestions (L7); no automatic action follows from AI output.
- [ ] Accepted: a second factor does not help against a stolen live session; limits are idle 7 d,
      absolute 30 d, revoke all.
- [ ] Accepted: if Cloudflare Pages is down, the app is down (D9, D10). Fallback is gmail.com.
- [ ] Deferred: RSVP `.ics` as inline `text/calendar` (not security).
- [ ] Deferred: per-IP throttling. Needs a trusted client IP (B4 makes that possible later).
- [ ] Deferred: Cloudflare Access in front of the app. Redundant once passkeys are mandatory.
- [ ] Unverified, check during the work: Gmail's handling of forged own `From` (C5), `\Sent` on
      mail-to-self (C5), bare CR at the MTA (C7), `webauthn-rs` without OpenSSL (A4), rogue service
      worker behaviour (N6), `SameSite` on the GitHub callback chain (reason for D3).
- [ ] Dropped: L19, L4, A8 as own items, export step-up, header allowlist, device-management UI.
