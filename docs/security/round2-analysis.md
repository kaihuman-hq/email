# Security audit, round 2: verification, chains, auth design

Date: 2026-12-06. Base: `round1-findings.md`. Read-only round, no code changed.
Method: every round 1 row re-read against code; three slices (auth/HTTP, mail content, CI/deploy).
Live test: only 9 unauthenticated GETs against `mail.kaihuman.com` for N1. Not run: `cargo audit`,
`cargo deny`, `pnpm audit` (not installed), browser tests, anything that depends on Gmail / MTA behaviour.

Result: 0 false positives in round 1. 2 severity changes (A8 down, L19 to info), X7 wider.
14 new findings: 2 HIGH, 4 MED, 8 LOW.

## Round 1 rows, verified

| id | status | sev | file:line | fix |
|---|---|---|---|---|
| A1 | confirmed | HIGH | `server/src/web/auth.rs:42-43,80-83` | Server-side sessions (see auth design). Cookie = `hex(APP_TOKEN)`, so any cookie leak is the login secret. |
| A2 | confirmed | HIGH | `auth.rs:64-74`; `config.rs:738-740` | Global login throttle. A per-IP limit is useless: no trusted client IP exists (N8). |
| A3 | confirmed | HIGH | `auth.rs:59-89` | Passkey (see auth design). |
| A4 | confirmed, scope narrowed | HIGH | `web/mod.rs:95-134`; `github_routes.rs:57-70` | Exploitable only from a `*.kaihuman.com` sibling (`email.`, `auth.`); `pages.dev` / `fly.dev` are public suffixes, so cross-site there. All `Form` handlers exposed; `Json` routes are not (preflight). Fix: `Sec-Fetch-Site` / `Origin` check on every non-GET. |
| A5 | confirmed | MED | `deploy/fly.toml:6-12`; `web/functions/[[path]].ts` | Shared-secret header from the Pages function, checked by the server. |
| A6 | confirmed | MED | no CSP / XFO / HSTS anywhere | Header layer. Framing with the cookie works only for same-site framers (Lax). |
| A7 | confirmed | MED | `auth.rs:81` | `/logout`, idle + absolute expiry. |
| A8 | confirmed, down | LOW | `auth.rs:75-83` | Planted cookie cannot be valid (value is the secret): lockout only, no fixation. `__Host-` prefix anyway. |
| A9 | confirmed | MED | `web/mod.rs:83-91,137-146` | Timeout + concurrency layer; only axum's 2 MB body default exists. |
| X1 | confirmed | HIGH | `signature_routes.rs:84-86`; `sender/mod.rs:262-266` | pulldown-cmark default options pass raw HTML; reply is `text/html`. ammonia on `md_html` output. |
| X2 | confirmed, wider | HIGH | `signature_routes.rs:60-74,107-110` | Same fix. Also reaches outgoing mail (N3). |
| X3 | confirmed | MED | `imap/parse.rs:226-229,270-288` | `img src`: only `cid:` / `data:`, rest to `data-src`. |
| X4 | confirmed | MED | `imap/parse.rs:192-218` | Drop style values containing `\`. |
| X5 | confirmed | MED | `web/templates.rs:1227-1234` | CSP `<meta>` in `message_doc`. Sandbox is `allow-popups allow-popups-to-escape-sandbox` only. |
| X6 | confirmed | MED | `imap/client.rs:21-22`; `imap/sync.rs:29,474-476` | `RFC822.SIZE` first, caps. |
| X7 | confirmed, wider | MED | `imap/sync.rs:1028,1042-1045,1097,1148`; `db/thread_state.rs:384-386` | Forged own `From:` also skips Screener, all smart rules (block rules too), Double-check and mute. "Own" only with `\Sent` or an outbox Message-ID. Delivery depends on Gmail's DMARC handling (unverified). |
| O1 | confirmed | MED | `compose_extra.rs:229-246`; `unsubscribe.rs:95-135` | Show recipient + subject, cap `body`, undo delay. |
| C1 | confirmed | HIGH | `.github/workflows/deploy-server.yml:12-13` | SHA-pin (`setup-flyctl@master`, `checkout@v4`). |
| C2 | confirmed | HIGH | `deploy-web.yml:27-39`; `deploy-landing.yml:54-68` | Exact wrangler in lockfile, `--rev <sha>`, SHA-pin actions. |
| C3 | confirmed | MED | three `deploy-*.yml`; `scripts/setup-deploy.sh:87` | `permissions: contents: read`, protected environment, gate on CI, shorter Fly token. |
| L1-L6, L8-L18 | confirmed | LOW | as round 1 | as round 1. L12: `UrlRelative::Deny`; reachable GETs only mark read / call the AI provider. L15: bare CR is written raw by mail-builder; split at the MTA unverified. |
| L7 | confirmed, wider | LOW | `triage/ai.rs:594-640` | Also cost: one provider call per new Screener thread, no budget. |
| L19 | down | INFO | `ai_templates.rs:231` | `htmlLink` comes from the Google Calendar API, not from mail. |

## New findings

| id | sev | file:line | exploit sketch | fix |
|---|---|---|---|---|
| N1 | HIGH (latent) | `web/functions/[[path]].ts:7-9` | `new URL(pathname + search, BACKEND_URL)`: a path starting `//host` or `/\host` resolves to that host (reproduced in node), and all headers incl. `Cookie` are forwarded. One click on `https://mail…//evil.example/` would hand over the cookie = login secret (A1) and serve attacker HTML on the mail origin. Live: 9 path variants all returned the app shell, not the foreign host, so not exploitable today; it rests on undocumented edge behaviour. | Set only `.pathname` / `.search` on `new URL(BACKEND_URL)`, 400 if origin differs; header allowlist. |
| N2 | HIGH | `server/src/workflow/mod.rs:111-118,298-303` | Any sender adds `List-ID: <repo.owner.github.com>` + `X-GitHub-Reason: review_requested`: mail joins the trusted GitHub stack, gets Dev label and "needs you"; an existing stack rule moves it past the Screener. No spoofed `From` needed. | Require `From @github.com` for GitHub groups and reasons. |
| N3 | MED | `sender/mod.rs:271-286` | Signature planted through A4 + X2 is put raw into the HTML part of every outgoing mail (tracking pixel, phishing link), persistent. | Sanitize `md_html` output (closes L17 too). |
| N4 | MED | `web/templates/services.rs:356-361,403,59-61,160` | Double-check is silenced by one genuine brand link; `link_hosts` misses `HTTPS://`, `//evil`, `\\evil`; brand sets hold user-content domains (`github.io`, `amazonaws.com`, `googleusercontent`-style). | Warn on any foreign host; normalise URLs; drop user-content domains. |
| N5 | MED | `deploy-landing.yml:55-66` | Cached `~/.cargo/bin` under a fixed key is executed and its output deployed with the CF token; a bad first install persists. Fork PRs cannot poison it. | `--rev`, hash in cache key. |
| N6 | MED (after any origin XSS) | `web/public/sw.js`; no CSP | Script on the origin can register its own service worker with scope `/` and survive the fix of the XSS. Not browser-tested. | CSP `worker-src 'self'`; `Clear-Site-Data` once after fixes. |
| N7 | LOW | all authenticated routes | No `Cache-Control: no-store` on authenticated HTML / JSON. Cache deception is blocked by routing (`routes.rs:92`). | `no-store` behind auth. |
| N8 | LOW | `[[path]].ts:9` | Client-supplied `X-Forwarded-For` / `CF-Connecting-IP` pass through; nothing reads them today. Any future per-IP throttle would be spoofable. | Strip and set in the function; trust only with the A5 shared secret. |
| N9 | LOW | `github_routes.rs:152`; `github.rs:395-397` | Sibling page posts a junk callback: pending GitHub sign-in is cancelled. Token fixation is blocked (one-time 128-bit state). | Origin check; do not burn state on a wrong value. |
| N10 | LOW | `ai_routes.rs:24,101-110` | `GET /threads/{id}/ai/reply` calls the provider on a Lax top-level navigation (ids hard to guess). | POST. |
| N11 | LOW | `web/src/islands/recipients.ts:4`; `compose.rs:36-41` | Display name `"spy@evil.example; Boss"` becomes the suggestion for a real contact; picking it adds a hidden recipient (`;` is a separator server-side). | Strip `;` and control chars; names only from mail I sent. |
| N12 | LOW | `triage/rules.rs:44-47`; `thread_state.rs:384-386` | A sender who knows one Message-ID is threaded by Gmail into an existing conversation and skips the Screener; reply then quotes the attacker's message. Forged own `From:` un-mutes. | Screen unknown senders inside known threads; fix X7. |
| N13 | LOW | `web/src/images.ts:31-37` | "Always load images from this sender" keys on a spoofable `From`. | Drop, or require DMARC pass (not stored today). |
| N14 | LOW | `deploy-server.yml:12-14`; no `.dockerignore`; `ics.rs:179,447` | Whole checkout incl. `.git` (with the job token) goes to the Fly builder; RSVP subject can carry a raw newline to JSON providers (unverified). | `.dockerignore`, `persist-credentials: false`; strip CR/LF. |

Checked and fine this round: auth covers the fallback, HEAD, trailing slash, percent-encoding; no code
trusts `X-Forwarded-*` / `Host` (except `same_origin`); no open redirect; SSE and `/notify/pending`
behind auth; `sw.js` has no fetch handler; cookie is host-only; no fork-PR path to secrets; no
`${{ github.event.* }}` in `run:`; no secret in 177 commits (pickaxe scan, all refs); config holds env
names only; mock mode unreachable from the `email` binary; no mail content in logs at the default level;
outbox claim / cancel are atomic; unsubscribe SSRF guard holds; no `innerHTML` with mail data.

## Chains

1. **Sibling to full mailbox (works; needs script on any `*.kaihuman.com` page).** Auto-submit form
   `POST /signatures/preview` with `body=<img src=x onerror=…>` (A4: same-site, Lax cookie sent; X1:
   raw HTML, no CSP). Script then `fetch`es thread lists and `/export/*`, posts `/send` as the owner,
   passes `same_origin`, so GitHub export too. Cookie itself stays unreadable (HttpOnly).
2. **Persistence (works, same precondition).** One `POST /signatures` (X2): script on every visit to
   `/signatures`, attacker HTML in every sent mail (N3), optional rogue service worker (N6).
3. **One-click takeover (blocked today by the edge).** N1 + A1: link to `//evil.example/`, cookie =
   token, permanent login on the Fly hostname too (A5). Fix N1 regardless.
4. **Mail-only lure (works, no click to arrive).** N2 or X7 puts attacker mail in a trusted place
   ("GitHub, needs you" or "You"), N4 keeps Double-check quiet, X3 / X4 confirm the open. Ends in
   phishing for the single login secret (A3), which the auth design below removes.
5. **Send as owner without login (works, 2 owner keys).** Attacker controls `List-Unsubscribe` of the
   newest message; `Shift O` + Confirm sends attacker text to any address at once (O1).
6. **Blocked:** GitHub token fixation (one-time state), cross-site CSRF from unrelated sites (Lax),
   cache deception, SSRF through unsubscribe, fork-PR secret access.

## Auth design (decision)

**Passkey (WebAuthn, user verification required) + password (argon2id). Both, every login. No TOTP.**

- Why passkey: the realistic attacks here are phishing (chain 4) and secret leak (A1, N1). A passkey is
  bound to the origin and never leaves the device, so both fail. `webauthn-rs`, RP ID
  `mail.kaihuman.com` (siblings and the Fly hostname cannot assert), UV required, resident key.
- Why also a password: covers a stolen unlocked device or a compromised passkey-sync account. Stored as
  argon2id (m=64 MiB is too much for a 256 MB VM: use m=19 MiB, t=2, p=1, one verification at a time),
  minimum 14 chars, never the session value.
- Why not TOTP: phishable in real time, and its shared secret would sit in the same database as the
  mail. It adds little once a passkey is mandatory.
- Order and throttle: passkey assertion first, password second; one generic error. Global limiter
  (5 failures, then exponential backoff to 15 min) instead of per-IP (N8); failures logged.
- Sessions: `sessions` table, 256-bit random id, SHA-256 stored, cookie
  `__Host-mail_session; Secure; HttpOnly; SameSite=Strict; Path=/` (the `/` shell is public, so Strict
  costs nothing). Idle 7 days, absolute 30 days, new id at login, `/logout`, device list with revoke.
  Passkey re-check (10 min window) for: add / remove passkey, change password, bulk export, GitHub export.
- Request hardening shipped with it: `Sec-Fetch-Site` / `Origin` check on all non-GET (A4), CSP +
  `frame-ancestors 'none'` + HSTS + `no-store` (A6, N6, N7), Pages-to-Fly shared secret (A5, N8).
- Recovery: register two passkeys (device + hardware key or phone). Break-glass only through Fly:
  `fly secrets set AUTH_ENROLL=<random>` opens a 15-minute enrol page, single use, logged, and revokes
  all sessions. No mail-based reset (this is the mailbox). Fly and GitHub accounts need their own 2FA,
  because deploy rights equal mailbox access (C1-C3).
- Migration: sessions + password first (A1, A2, A7, A8), then passkey enrol while logged in, then make
  it mandatory and delete `APP_TOKEN`.

## Order for round 3

1. N1 (5-line fix), A4 + X1 + X2 + N3 (closes chains 1-2).
2. Auth design above (A1-A3, A7, A8), with A5, A6, N6-N8.
3. N2, X7, N4, O1 (mail-only lures and actions).
4. C1-C3, N5, N14 (owner or `splice`: template-owned workflow files).
5. X3-X6, A9, then LOW rows.
