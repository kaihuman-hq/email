# Security audit, round 1: findings

Date: 2026-12-06. Scope: whole repo (server, web, CI, deploy). Read-only round, no code changed.
Threat model: public source, single owner, attacker can send any email and reach both hostnames.

Counts: CRIT 0, HIGH 8, MED 12, LOW 19.

Not done: `cargo audit` / `cargo deny` (not installed in the audit box), git-history secret scan,
live tests against production. The sanitizer bypasses (X3, X4) were confirmed by running the real
`parse.rs` code against ammonia 4.2.5; all other rows come from reading code.

## Findings

| id | area | file:line | sev | exploit sketch | fix idea |
|---|---|---|---|---|---|
| A1 | Session | `server/src/web/auth.rs:42-43,80-83` | HIGH | Cookie value is `hex(APP_TOKEN)`: one leaked cookie is the login secret itself, valid until the Fly secret changes; nothing can be revoked. | `sessions` table: random 256-bit id stored hashed, expiry, rotation, device list. |
| A2 | Brute force | `server/src/web/auth.rs:64-74`; `web/mod.rs:83-90`; `config.rs:738` | HIGH | `POST /login` has no rate limit, lockout, delay or failure log; token strength is not enforced (any non-blank value). | Per-IP + global throttle with backoff, log failures, refuse to start with a token under 32 chars. |
| A3 | Single factor | `server/src/web/auth.rs:59-89` | HIGH | One static secret typed into a form guards the mailbox and sending; phishing or a keylogger is enough. | Passkey (`webauthn-rs`) or TOTP as second step (needs A1 first), or Cloudflare Access in front. |
| A4 | CSRF | `server/src/web/mod.rs:95-134`; `github_routes.rs:55-70,176,232` | HIGH | Only two routes check `Origin`; all other POST/DELETE (`/send`, bulk delete, rules, signatures, unsubscribe, RSVP) rely on `SameSite=Lax`, which any `*.kaihuman.com` page bypasses. | `same_origin` / `Sec-Fetch-Site` middleware on every non-GET; require `Origin`. |
| X1 | XSS (reflected) | `server/src/web/signature_routes.rs:85`; `sender/mod.rs:262` | HIGH | `POST /signatures/preview` returns markdown with raw HTML as `PreEscaped`; a sibling-site auto-submit form (see A4) runs script on the mail origin. | Sanitize preview with ammonia or drop `Event::Html`/`InlineHtml`; fix A4. |
| X2 | XSS (stored) | `server/src/web/signature_routes.rs:60-74,107` | HIGH | Same form can `POST /signatures` to store `<img onerror>`; runs when the owner opens `/signatures` (preview on load). | Same as X1; sanitize at render too. |
| C1 | CI supply chain | `.github/workflows/deploy-server.yml:12-13` | HIGH | `setup-flyctl@master` and `checkout@v4` run in the job holding `FLY_API_TOKEN`; a compromised action deploys an image that reads all secrets and the mail DB. | Pin by commit SHA. |
| C2 | CI supply chain | `.github/workflows/deploy-web.yml:23`; `deploy-landing.yml:21,25` | HIGH | `npx --yes wrangler@3` and `cargo install --git` (branch HEAD) run with `CLOUDFLARE_API_TOKEN`; a bad release can swap the Pages proxy that sees every session cookie. | Exact wrangler version in lockfile, `--rev <sha>`, SHA-pin all actions. |
| A5 | Deploy bypass | `deploy/fly.toml:1-12`; `web/functions/[[path]].ts:5-15` | MED | The Fly hostname serves the full app, so any WAF / rate limit / Access policy on the Pages domain is bypassed. | Shared-secret header from the Pages function, or a private Fly service. |
| A6 | Headers | `server/src/web/routes.rs:47-49,79-95`; `web/mod.rs:84-92` | MED | No CSP, `frame-ancestors`, HSTS, `nosniff`, Referrer-Policy, COOP: clickjacking, and any HTML injection becomes script. | One header layer in `router()` with a strict CSP. |
| A7 | Logout / lifetime | `server/src/web/auth.rs:81`; `web/mod.rs:98` | MED | No `/logout`; 30-day cookie with no idle timeout. | Logout route; idle + absolute expiry (with A1). |
| A8 | Cookie | `server/src/web/auth.rs:75-83`; `config.rs:222` | MED | No `__Host-` prefix, `Secure` only when `base_url` is https: a sibling subdomain can plant or shadow the cookie. | `__Host-mail_session`, always `Secure` off loopback, `SameSite=Strict`. |
| A9 | DoS (HTTP) | `server/src/web/mod.rs:137-146` | MED | No request/header timeout or concurrency cap on a 256 MB VM; slow connections to `/login`, `/`, `/healthz` starve it. | `TimeoutLayer`, concurrency limit, small body limit on `/login`. |
| X3 | Image block bypass | `server/src/imap/parse.rs:226-229,270-288` | MED | `<img src="\\evil.example/p.gif">`, `/\evil`, `ht\ntps://` pass the remote check but load remotely: read receipt + IP on open. | Allow only `cid:`/`data:` in `img src`, move the rest to `data-src`. |
| X4 | CSS remote load | `server/src/imap/parse.rs:192-218` | MED | `background:\75rl(https://evil/a)` and `\69mage-set(...)` survive `clean_style` (no CSS escape decoding). | Drop `style` values containing `\`, or allowlist properties. |
| X5 | Frame CSP | `server/src/web/templates.rs:1227-1233` | MED | `message_doc` has no CSP, so nothing backs up X3/X4 or a future sanitizer gap. | `<meta>` CSP `default-src 'none'; img-src data: cid:; style-src 'unsafe-inline'`, relaxed on "Load images". |
| X6 | DoS (IMAP) | `server/src/imap/client.rs:23`; `imap/sync.rs:29,474-476` | MED | 50 full bodies per chunk, no size cap; a burst of ~25 MB mails OOMs the VM and it crash-loops (cursor advances after the chunk). | Fetch `RFC822.SIZE` first; cap per message and per chunk. |
| X7 | Sender spoofing | `server/src/web/templates.rs:643,1375-1380` | MED | Forged `From:` = owner's address renders as "You" with the own-mail avatar and is routed to Needs answer. | "Mine" only with Gmail `\Sent` or a Message-ID from the outbox. |
| C3 | CI secrets | `deploy-server.yml`, `deploy-web.yml`, `deploy-landing.yml`; `scripts/setup-deploy.sh:87` | MED | No `permissions:` block, no protected environment, Fly token valid one year. | `contents: read`, environment limited to `main`, shorter token. |
| O1 | Outbox abuse | `server/src/web/compose_extra.rs:229-246`; `unsubscribe.rs:95-135`; `web/src/islands/compose-extra.ts:233-234` | MED | `List-Unsubscribe: <mailto:anyone?subject=..&body=..>`: Shift+O + Confirm sends attacker text to an attacker address from the owner, confirm shows only a display name, no undo delay. | Show recipient + subject, drop/cap `body`, use `UNDO_DELAY_SECS`. |
| L1 | Container | `deploy/Dockerfile:2,9,21-28` | LOW | Runs as root; base images pinned by tag only. | `USER` + chowned `/data`; pin `@sha256`. |
| L2 | GET mutates | `server/src/web/github_routes.rs:127-135` | LOW | Cross-site navigation to `/github/login` overwrites a pending sign-in state. | POST only. |
| L3 | Info leak | `server/src/web/routes.rs:28-36,59-76` | LOW | `/healthz` returns raw DB error text; unauthenticated `/` differs when the Screener has mail. | Fixed "unavailable"; same shell before login. |
| L4 | Token compare | `server/src/web/auth.rs:21-23` | LOW | Early return on length mismatch leaks token length. | Compare SHA-256 digests with `subtle`. |
| L5 | SSRF (push) | `server/src/web/notify_routes.rs:224-243`; `push.rs:63-69,181-197` | LOW | Authenticated `/push/subscribe` stores any https URL; server POSTs there on each mail, follows redirects, no private-IP check. | Allowlist push hosts or reuse `unsubscribe::check_target`. |
| L6 | kaihuman client | `server/src/kaihuman.rs:63-72`; `web/routes.rs:674` | LOW | No timeout; error text with the webhook URL is returned in the 502 body. | `http_client()` + `without_url()`. |
| L7 | AI data flow | `server/src/triage/ai.rs:208-212,594-640` | LOW | With `[ai] enabled`, Screener threads go to the provider; prompt injection can skew suggestions and `extracted` JSON (no auto action). | Document; treat `extracted` as untrusted downstream. |
| L8 | RSVP target | `server/src/web/ai_routes.rs:141-190`; `ics.rs:412,446` | LOW | Reply goes to the `.ics` `ORGANIZER`, which may differ from the sender. | Show organizer; warn on mismatch. |
| L9 | Unsubscribe link | `server/src/web/compose_extra.rs:247`; `compose-extra.ts:249` | LOW | Opens an attacker https URL in a new tab after Confirm. | Show the host in the confirm. |
| L10 | Data at rest | `server/src/db/mod.rs:88-92`; `push.rs:124-128` | LOW | Plaintext SQLite (mail, outbox, VAPID private key) with default file mode; Fly snapshots hold it too. | `chmod 600`, `vapid_key_env`, document snapshots. |
| L11 | JS deps | `.github/workflows/ci.yml`; `web/package.json`; `deny.local.toml:12-15` | LOW | No advisory scan for JS deps; two Rust "unmaintained" ignores until 2027-03-01. | `pnpm audit --prod` in `ci-extra.sh`. |
| L12 | Relative links | `server/src/imap/parse.rs:157-178`; `templates.rs:1275` | LOW | `<a href="/export/...">` in mail resolves to the app origin and opens unsandboxed with the cookie. | Keep only `http(s):` / `mailto:` hrefs. |
| L13 | srcdoc rewrite | `web/src/images.ts:11` | LOW | "Load images" regex can break attribute quoting (`alt="a src=b"`); only the missing `allow-scripts` stops it. | Rewrite with `DOMParser`. |
| L14 | Render-time block | `server/src/web/templates.rs:1221-1225` | LOW | Second-pass image block is a raw string replace; misses X3 forms. | Reuse the tokenizing `parse::block_remote_images`. |
| L15 | Header injection | `server/src/web/compose.rs:258-270`; `sender/mod.rs:214-224` | LOW | Attacker Message-ID with bare CR lands raw in In-Reply-To/References (split needs a lenient MTA; not verified). | Reject ids with control chars or whitespace. |
| L16 | Recipients | `server/src/web/compose.rs:239-242` | LOW | Validation is only `contains('@')`. | Strict addr-spec parse. |
| L17 | Outgoing HTML | `server/src/sender/mod.rs:262-266` | LOW | Raw HTML allowed in compose bodies; an injected AI draft can carry hidden HTML or trackers. | Disable raw HTML in `md_html`. |
| L18 | Markdown export | `server/src/export/markdown.rs:57-90` | LOW | Attacker subject/body unescaped in `.md` committed to the owner's repo. | Escape or fence bodies. |
| L19 | Agenda link | `server/src/web/ai_templates.rs:231` | LOW | `htmlLink` into `href` without a scheme check. | Require `https://`. |

## Checked and fine

- Routes: all behind `require_auth` except `/`, `/login`, `/healthz`, embedded assets; SSE, push, export, GitHub included.
- Mock mode: only the demo example calls `web::mock::router`; no config or env reaches it in the `email` binary.
- No CORS layer; no open redirect; GitHub `state` is one-time, 10 min, server memory; token never reaches browser or logs.
- Sanitizer drops script/style/form/svg/base/meta/link/`on*`/`javascript:`; iframe sandbox has no `allow-scripts` / `allow-same-origin`.
- Templates are maud auto-escaped (only X1 breaks it); no dynamic `innerHTML` in TS; no attachment download route.
- SQL: bound parameters everywhere, LIKE escaped, FTS quoted, ORDER BY enum.
- One-click unsubscribe POST: https only, public IPs, DNS pinned, no redirects, 10 s timeout. No image proxy.
- TLS: rustls + webpki roots for IMAP/SMTP/HTTP, no `danger_accept_invalid_*`.
- Secrets: env names only, never rendered or logged; template-owned workflows are SHA-pinned, no `pull_request_target`.

## Suggested order for round 2

1. A4 + X1 + X2 (Origin middleware, sanitize signature preview): closes the only script-execution chain.
2. A1 + A2 + A7 + A8 (real sessions, throttle, logout, `__Host-` cookie), then A3 (passkey).
3. C1 + C2 + C3 (pin deploy workflows; template-owned files need the owner / `splice`).
4. A6 + X5 + X3 + X4 (CSP in app and frame, stricter image/CSS rules).
5. A5, A9, X6, O1, X7; then the LOW rows.
