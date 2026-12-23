# Deploy runbook

Three targets: backend on Fly.io, app and landing on Cloudflare Pages. CI deploys on push to `main` (path-filtered) or via manual dispatch.

## Already provisioned
| What | Name |
| :--- | :--- |
| Fly app (org `adam-urban`, region `fra`) | `kaihuman-email` → `https://kaihuman-email.fly.dev` |
| Fly volume | `data` (1 GB, `fra`), mounted at `/data` |
| Fly IPs | shared IPv4 + dedicated IPv6 |
| Pages app | `email-app` → `https://mail.kaihuman.com` (`BACKEND_URL=https://kaihuman-email.fly.dev`) |
| Pages landing | `email-landing` → `https://email.kaihuman.com` |

## Owner steps (values never go in the repo or chat)
1. GitHub repo secrets: `FLY_API_TOKEN` (Fly dashboard → app `kaihuman-email` → Tokens → deploy token),
   `CLOUDFLARE_API_TOKEN` (template "Cloudflare Pages: Edit"), `CLOUDFLARE_ACCOUNT_ID`.
2. Fly app secrets (dashboard → `kaihuman-email` → Secrets, or `fly secrets set -a kaihuman-email ...`):
   - `GMAIL_APP_PASSWORD`: Google app password (needs 2-Step Verification): https://myaccount.google.com/apppasswords
   - `APP_TOKEN`: your login token for the app; generate one, e.g. `openssl rand -hex 32`.
   - `EMAIL_CONFIG_TOML`: contents of your edited `config.example.toml` (Gmail username; identities and providers are optional: your Gmail address is always an identity and the default From, sent via Gmail SMTP; custom identities are added next to it, `[gmail] default_identity = false` keeps your own default).
   - Other provider keys (only if you configure them), named by `*_env` in that TOML (e.g. `RESEND_API_KEY`, `CF_EMAIL_TOKEN`, `SES_SMTP_USER`/`SES_SMTP_PASS`).
3. Gmail: enable IMAP (Gmail settings → Forwarding and POP/IMAP).
4. Re-run the deploy workflows (Actions → deploy-server / deploy-web / deploy-landing → Run workflow) or push to `main`.

The image sets `EMAIL_BIND=0.0.0.0:8080` and `EMAIL_DB_PATH=/data/mail.db`; they override `server.bind` and `server.db_path` from the TOML. Manual deploy: `fly deploy -c deploy/fly.toml --dockerfile deploy/Dockerfile .` (repo root). Health: `GET /healthz`.

## Login and recovery

- `/login` shows what is usable: the token form while `APP_TOKEN` (`server.auth_token_env`) is set; "Sign in
  with passkey" once a passkey exists, followed by the password when one is set; with neither, how to enrol.
  Every failure says "Login failed". Enrol and manage passkeys, password and sessions on `/security`.
- Sessions live server-side (cookie `__Host-mail_session`, idle 7 d, absolute 30 d); "Revoke all" on
  `/security` ends them all. Token login takes 1 attempt / s; the password stage allows 5 failures, then backs
  off up to 15 min.
- Break-glass: `fly secrets set -a kaihuman-email AUTH_ENROLL=<value from openssl rand -hex 32>` (name:
  `server.enrol_secret_env`). `/auth/enrol` takes it for 15 min after a start (`fly machine restart -a
  kaihuman-email` or a deploy opens a new window), once per value; it ends every session and gives a 15 min
  session that can only add a passkey and set a password. Then `fly secrets unset -a kaihuman-email AUTH_ENROLL`.
- Order of steps, rollback and the lock-out checklist: `docs/security/owner-steps.md`, "WS-A".

## Notifications / Web Push (v11-c)
- Nothing to set: a VAPID key is generated on first start and kept in SQLite (`app_kv.vapid_pkcs8`). Optional `[push]` in the TOML: `enabled` (default true), `subject` (default `mailto:<gmail>`), `vapid_key_env` (env var holding a base64url PKCS#8 P-256 key, e.g. a Fly secret). Changing the key invalidates existing browser subscriptions (turn push off/on in the bell popover).
- `/sw.js` must be served by Pages (it is excluded in `web/public/_routes.json`); `/events` goes through the Pages Function with `Cache-Control: no-cache, no-transform`.
- Fly needs outbound HTTPS to push services (fcm.googleapis.com, updates.push.services.mozilla.com, web.push.apple.com); no inbound change.
- What is tested / what stays manual. Automated: the VAPID JWT (header, `aud`, `sub`, `exp` <= 24 h), its ES256 signature and the request shape (POST, `TTL`, `Urgency`, empty body, `Authorization: vapid t=..., k=...`) against a local fake push service, plus subscription cleanup (404 / 410 delete, 201 / 429 / 5xx keep) in `server/tests/push_fake_service.rs`; the service worker in `web/src/sw.test.ts`; a mocked PushManager in `web/e2e/push-mock.mjs`. Manual: real delivery through FCM / Mozilla / Apple (cannot run headless). Since fix3, "Send test notification" (`POST /notify/test`) answers per device with the push service host and its HTTP status, and the bell popover shows them under the diagnostics line (`push test: fcm.googleapis.com 201 ok`).
- Manual check, once per browser / device (about 2 minutes each):
  1. Desktop Chrome (FCM): open the app in a normal profile (not incognito), bell -> "Turn on", allow, tick "Also when no tab is open (push)".
  2. Click "Send test notification": a page notification shows; the diagnostics line reads `push test: fcm.googleapis.com 201 ok` (any 2xx is fine).
  3. Click "Send test notification" again and switch to another app at once (or minimize the browser): the system notification "Test notification" arrives through the push service (a focused tab stays silent). For a closed app: open the app on a second device, close every tab here, send the test from there; it arrives here. Click it: the app opens.
  4. Firefox (Mozilla autopush): same steps; expect `updates.push.services.mozilla.com 201 ok`.
  5. iPhone / iPad (Apple, iOS 16.4+): Safari -> Share -> "Add to Home Screen", open the app from the home screen icon, then steps 1-3; expect `web.push.apple.com 201 ok`. In a Safari tab push is unavailable (bell shows push `unavailable`).
  6. macOS Safari: steps 1-3; expect `web.push.apple.com 201 ok`.
- Reading the line: `201 ok` = the service accepted the push (if nothing shows on the device now, check OS notification settings / focus mode); `403 failed` = VAPID key mismatch (turn push off and on in the bell); `404` / `410 failed` = the subscription is gone and was deleted (turn push on again); `413` / `429` / `5xx` = service side, retry later; `no answer (...)` = Fly could not reach the host (outbound HTTPS); `push is off on the server` = `[push] enabled = false`; `no device subscribed` = tick "Also when no tab is open" first. `fly logs -a kaihuman-email` shows `web push failed` on errors.

## DNS / mail
- The Fly host is not shown to users; only Pages talks to it.
- Default sending is Gmail SMTP (smtp.gmail.com:587, same app password); Gmail files the mail in Sent and the app skips its own IMAP APPEND. No DNS needed.
- Optional own sending domains: add the SPF/DKIM/DMARC records your provider (Cloudflare Email / Resend / SES) gives you. Inbound: Cloudflare Email Routing forwards to Gmail.

## Sending addresses

The app lists its From addresses (read-only) at `/identities` (palette: "Sending addresses"; linked from Compose and `/signatures`), with copy buttons for everything below and a TOML snippet of the current config. Secret values are never shown, only env var names and whether each is set.

- Gmail alias (`provider = "gmail"`): first add and verify it in Gmail → Settings → Accounts → "Send mail as" (otherwise Gmail rewrites From), then add `[[identities]]` with `email`, `name`, `provider = "gmail"`.
- Own domain: add a `[providers.x]` block (`cloudflare`: `account_id`, `api_token_env`; `resend`: `api_key_env`; `ses_smtp`: `host`, `port`, `username_env`, `password_env`) and an `[[identities]]` block with `provider = "x"`. Set the secret: `fly secrets set -a kaihuman-email CF_EMAIL_TOKEN='<token>'` (placeholder; never commit it). Add the provider's SPF, DKIM and DMARC records.
- Change: edit the block (`email` is the key). Default From: `[gmail] default_identity = false` plus `default = true` on the identity. Remove: delete the block (the Gmail address always stays listed).
- Apply: the config lives in the Fly secret `EMAIL_CONFIG_TOML`; keep the TOML in a local `config.toml`, then `fly secrets set -a kaihuman-email EMAIL_CONFIG_TOML="$(cat config.toml)"` (restarts the app). Check with `fly secrets list -a kaihuman-email`, then open Compose and look for the new From. Local runs: `EMAIL_CONFIG=config.toml cargo run -p email-server`.

## Local demo / mock mode (v12)

Fake data on an in-memory DB, nothing is synced or sent. Mock mode skips the login (design review):

```bash
(cd web && pnpm install && pnpm build)
DEMO_MOCK=1 cargo run -p email-server --example demo   # or: ... --example demo -- --mock
# open http://127.0.0.1:8099 (DEMO_ADDR to change)
```

`/security` in mock mode shows seeded passkeys and sessions; `DEMO_STEPUP=1` starts with changes unlocked.

Without `DEMO_MOCK` the demo asks for a token: `DEMO_TOKEN=demo cargo run -p email-server --example demo`.

Calendar config (`[calendar]`; owner steps: `docs/security/owner-steps.md`, "v18 calendar"): `enabled = true`;
`public_origin = "https://<origin>"` builds the OAuth redirect URI (never taken from `Host`); `token_key_env` (default
`CAL_TOKEN_KEY`) names the env var whose value seals the stored refresh token; `client_id_env` / `client_secret_env`
(`GOOGLE_CLIENT_ID` / `GOOGLE_CLIENT_SECRET`); `days` (agenda length); `ical_url_env` (read-only feed); the rest are test overrides.

Calendar in the demo (`/calendar`, `#calendar`): the demo serves a fake Google Calendar API on
`127.0.0.1:8098` (`server/examples/demo/calendar.rs`; seeded relative to today, in memory, never real
Google). `DEMO_CAL` picks the state:

```bash
DEMO_MOCK=1 cargo run -p email-server --example demo                  # connected, editable
DEMO_MOCK=1 DEMO_CAL=off cargo run -p email-server --example demo     # not connected (Connect button)
DEMO_MOCK=1 DEMO_CAL=readonly GOOGLE_CALENDAR_ICAL_URL=http://127.0.0.1:8098/cal.ics \
  cargo run -p email-server --example demo                            # feed only, read-only banner
DEMO_MOCK=1 DEMO_CAL=error cargo run -p email-server --example demo   # Google answers 500 (error + Retry)
```

`curl http://127.0.0.1:8098/debug/send-updates` shows the last `sendUpdates` a write carried.


## Agent access

Lets an agent (Claude.ai connector, or a script) read mail, write drafts and organize threads. It cannot send: `request_send` only marks a draft, you send it from the composer.

1. Pages Function: `PROXY_SECRET` must be set in Pages and in Fly (the server refuses to start with agents on and no secret). The Pages Function never sends the secret: it signs each request in `X-Proxy-Sig` (HMAC-SHA256 over time, client IP from `cf-connecting-ip`, method, path; 60 s window; `web/src/proxy-core.ts`, `server/src/web/proxy_sig.rs`), and the server reads the client IP only from that signature. The agent routes refuse the old raw `X-Proxy-Auth` header; the web routes still take it (and log once) so an older Pages deploy keeps working. Both deploy on merge. One time only: if the Pages deploy finishes before the Fly deploy, the old server sees no raw header and answers 404 until Fly is done (a few minutes). Check after deploy: `curl -si https://kaihuman-email.fly.dev/mcp -X POST` answers 404.
2. Cloudflare: a rule that skips bot challenges for `/mcp`, `/oauth/token`, `/.well-known/oauth-*` (test with `curl` from outside).
3. Config: `[agent] enabled = true` and `anthropic_cidrs = [...]` (the published Anthropic ranges; empty = grants with network "Anthropic" are refused). Apply: `fly secrets set -a kaihuman-email EMAIL_CONFIG_TOML="$(cat config.toml)"`. No new secret.
4. `/security/agents` (needs a passkey): create a client, copy id and secret (shown once).
5. Claude.ai: custom connector, URL `https://mail.kaihuman.com/mcp`, enter id and secret. Press Connect on the client, then connect in Claude within 10 minutes; tick only the scopes you need.
6. Drill: call `whoami`; Pause (calls answer 503); resume; revoke the grant (calls answer 401).

CLI (`cargo build -p email-cli`, binary `email-agent`): create a personal token on `/security/agents` (1-7 days; network = your own addresses or ranges, IPv4 /16 or narrower, IPv6 /32 or narrower, at most 16, or Anthropic's ranges; never "any"; a call from an address the token has not used before sends a notification), write it to a file with mode 0600, then
`EMAIL_AGENT_URL=https://mail.kaihuman.com EMAIL_AGENT_TOKEN_FILE=~/.config/email-agent/token email-agent whoami`
(also `search`, `list`, `thread`, `contacts`, `events <from> <to>`, `draft save|list|get|rm|send`, `tools`, `call <tool> <json>`, `--json`). The token is never an argument or printed; http is refused except on loopback; exit codes 3 / 4 / 5 / 6 = 401 / 403 / 429 / 503.

Local try-out: `DEMO_MOCK=1 DEMO_AGENT=1 DEMO_STEPUP=1 cargo run -p email-server --example demo` mounts the agent subtree with a fixed public test token (printed at start, loopback only); `node web/e2e/agents.mjs --shots`.

## Mobile app (WP-N: push, Face ID, QR, build)
Code: `mobile/src/native/{push,lock,pair-scan,Gate}` (every native call is behind `Platform.OS !== 'web'`, so `expo export -p web` never loads it), pure logic `pair-core` / `push-core` / `lock-core` (`cd mobile && pnpm test`), onboarding `mobile/app/onboarding/{notify,lock}.tsx`, EAS profiles `mobile/eas.json`. Placeholders to replace (no secrets are committed): `app.json` `extra.eas.projectId`, `eas.json` `submit.production.ios.{appleId,ascAppId,appleTeamId}`; bundle id `com.kaihuman.mail`, scheme `kmail`.
- Push payload the app expects (WP-S2): `{aps:{alert,badge,"thread-id"}, thrid}`; a tap opens `/thread/<thrid>` (behind Face ID when on). The device token goes to `PUT /api/v1/device` (`apns_env` = sandbox in dev builds). The pairing screen (WP-M1) uses `PairScan` + `parseQr` (QR text `<base_url>#<code>`) or `parseManual(address, code)`.
- Owner steps:
  1. Apple Developer Program, App Store Connect app with bundle id `com.kaihuman.mail`.
  2. APNs auth key (`.p8`): `fly secrets set -a kaihuman-email APNS_KEY="$(cat AuthKey_XXXX.p8)"`; config `[push] apns_key_id`, `apns_team_id`, `apns_topic = "com.kaihuman.mail"`.
  3. `cd mobile && pnpm install && npx eas-cli login && npx eas-cli init` (writes the project id into `app.json`).
  4. Simulator build: `npx eas-cli build -p ios --profile development`. Release to TestFlight: `scripts/testflight.sh` (or `pnpm testflight` in `mobile/`): checks the `submit` ids in `eas.json`, installs, runs tests + typecheck, logs in to Expo, runs `eas init` once if the project id is still a placeholder, then `eas build -p ios --profile production --auto-submit`. A TestFlight build expires after 90 days.
  5. Install from TestFlight; web `/security` -> "Add a phone"; scan the code.
- Device checklist (cannot run in the cloud box): glass dock; haptics on swipe / Clear; WebView links open in Safari; APNs alert, badge count and tap -> thread (also from a killed app); Hide content shows "New mail" only; Face ID on cold start and after 30 s away, tap waits behind it; QR scan + camera denial falls back to typing; SSE stays up through Pages (background 1 min, return, new mail appears).
- QR pairing device check (mobile2 WP-0): web `/security` -> "Add a phone" shows a QR of `kmail://pair?s=<base>&c=<code>`; point the iPhone Camera at it -> the app opens at Connect (host shown, tap Connect); on the phone itself open `/security` and tap "Open on this phone". A second scan of a used code shows "This code cannot be used". Screens `docs/design/mobile/pair-qr-{light,dark,expired}.png`.
- iOS widgets (mobile4, `mobile/targets/widget/`, plan `docs/plans/mobile4-widgets.md`): Inbox (small, medium, Lock Screen circular / rectangular / inline), Today (medium, large), Inbox zero (small, Lock Screen circular), iOS 18 control "New mail". Owner steps:
  1. developer.apple.com -> Identifiers: App Group `group.com.kaihuman.mail`; enable App Groups + Keychain Sharing on `com.kaihuman.mail` and on the new extension id `com.kaihuman.mail.KmailWidgets` (EAS creates the extension's identifier and profile on the first build when you let it manage credentials: answer yes to "generate a new provisioning profile" for both targets).
  2. `app.json` `ios.appleTeamId` (`5893T4Z373`) must be the team of the signing certificate: the keychain group is `<team>.com.kaihuman.mail.shared`.
  3. `cd mobile && npx expo prebuild -p ios --clean` (links the target; `Assets.xcassets` in the target folder is generated, ignored by git) or just `eas build` / `scripts/testflight.sh`.
  4. Device check: add each widget; numbers match the app's Today; a row opens its thread, the Screener line opens the Screener, the control opens the composer; after "Disconnect this phone" the widgets show "Open the app to connect"; with the app closed for 20+ min the widget still updates (own fetch of `/api/v1/widget`).
- Merge items for WP-N: M1's pair screen must use `PairScan` / `parseQr` / `parseManual`, then route to `/onboarding/notify`; M1/M2 call `setBadge(open)` where `home` / `actions` answers land and `unregisterPush()` on "Disconnect this phone" (`routeFromUrl` is for `kmail://` links).
