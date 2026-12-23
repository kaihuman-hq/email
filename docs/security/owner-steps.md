# Owner steps (security round 3)

Helper: `scripts/security-setup.sh <step>` (no step = list) runs the Fly / GitHub / Pages parts below
(`status`, `snapshot`, `github-env`, `proxy`, `token-off`, `token-on`, `break-glass`, `break-glass-off`);
secret values go through stdin only.

## WS-D (deploy, CI, supply chain, container)

Done in code: D1 (three deploy workflows: SHA pins where a sha was known, `permissions: contents: read`,
`persist-credentials: false`, `environment: production`, run only after `ci` succeeded on that SHA via
`workflow_run`, or manually), D2 wrangler (exact devDependency `3.114.17`, `pnpm exec wrangler`), D3
(`.dockerignore`, digest-pinned base images, non-root `app` uid 10001 via `deploy/entrypoint.sh`, DB file
mode 0600), D4 (`pnpm audit --prod --audit-level high` in `scripts/ci-extra.sh`; Rust advisories stay in
the CI deny step with the dated ignores of `deny.local.toml`; the same script fails on a `uses:` without a
40-hex sha).

Not verified here: a Docker image build and a start on a root-created volume (no Fly access, no full build in
this box). Test once on a staging machine; take a Fly volume snapshot first.

1. **GitHub environment `production`**: deployment branch `main` only (optional required reviewer = you).
   Move `FLY_API_TOKEN`, `CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_ACCOUNT_ID` into it; delete the repo-level copies.
   Until then the `environment: production` jobs run but read repo secrets as before.
2. **Tokens**: `fly tokens create deploy -a kaihuman-email -x 2160h` (90 days, calendar reminder), replace the
   1-year token. Scope the Cloudflare token to Pages edit on `email-app` and `email-landing` only.
3. **Branch ruleset on `main`**: PR + CI required.
4. **Pins I could not resolve (repo scope blocks reading other repos).** Both lines carry `owner-pin-pending`,
   which `scripts/ci-extra.sh` exempts; remove the marker once pinned:
   - `deploy-server.yml`: `superfly/flyctl-actions/setup-flyctl@master` -> `@<40-hex sha> # <tag>` and add
     `with: version: <flyctl version>`.
   - `deploy-landing.yml`: `cargo install --git https://github.com/cascivo/cascivo cascivo-web --locked` ->
     add `--rev <sha>` and put the rev in the `actions/cache` key (the cache step was dropped; re-add it with
     a sha-pinned `actions/cache` if build time matters).
5. **`renovate.json` (template-owned, guard refuses)**: add `"docker:pinDigests"` to `extends` so Renovate
   keeps the `@sha256` digests in `deploy/Dockerfile` current. Via `splice update --all` or the owner's PR.
6. Landing deploy now skips unless `landing/**` or its workflow changed in the CI-tested commit
   (`git diff HEAD~1`); a squash-merge keeps that accurate. Use `workflow_dispatch` to force.
7. Web and server deploys now run on every green `main` CI run (the old `paths:` filters do not apply to
   `workflow_run`).

## WS-A (sessions, passkey, password)

Done in code: A1-A9. Server-side sessions (`__Host-mail_session`, idle 7 d, absolute 30 d, `POST /logout`,
"Revoke all" on `/security`), token login and `/auth/enrol` each throttled to 1 attempt / s (separate gates), passkeys (own WebAuthn verifier, D7) with
an optional password as second stage, `/security` page, `/login` in four states, `AUTH_ENROLL` break-glass
(`/auth/enrol`). Every failed login says only "Login failed".

Never locked out: while `APP_TOKEN` is set, the token form stays on `/login` whatever is enrolled.

Steps, in this order; each one is reversible until step 5:

1. **Check `base_url`.** The passkey RP ID comes from it (D10). In your local `config.toml` (the source of
   `EMAIL_CONFIG_TOML`): `[server] base_url = "https://mail.kaihuman.com"`. If it differs, fix it and apply:
   `fly secrets set -a kaihuman-email EMAIL_CONFIG_TOML="$(cat config.toml)"`.
   Rollback: set the previous TOML the same way.
2. **Deploy** (merge to `main`, or `fly deploy -c deploy/fly.toml --dockerfile deploy/Dockerfile .`). Old
   cookies are ignored: log in once more with the token.
   Rollback: `fly releases -a kaihuman-email`, then `fly deploy -a kaihuman-email --image <previous image>`
   (the new tables stay, unused).
3. **Enrol on `/security`** (sidebar or palette "Security"): set the password (14+ characters, keep it in a
   password manager), "Add a passkey" (this device), add passkey 2 (hardware key or phone). Do not keep both
   in one synced account. Changes need "Confirm with passkey" (10 min window). Only while no passkey exists
   does a fresh token login count as that confirmation; once one does, a token login alone cannot add a
   passkey or change the password (a leaked token cannot plant its own factor).
   Rollback: remove a passkey on `/security` (the last one stays); a new password replaces the old one.
4. **Try it**: private window, `/login`, "Sign in with passkey", then the password. Repeat with passkey 2.
   Rollback: nothing to undo; the token still works.
5. **Remove the token** after 1-2 weeks of passkey logins: `fly secrets unset -a kaihuman-email APP_TOKEN`
   (restarts the app), then log in with passkey + password. `/security` shows "Token login: off".
   Rollback: `openssl rand -hex 32` (keep the value), then `fly secrets set -a kaihuman-email APP_TOKEN=<value>`.
6. **Recovery drill, once**: `openssl rand -hex 32` (keep the value), then
   `fly secrets set -a kaihuman-email AUTH_ENROLL=<value>` (restarts the app), open
   `https://mail.kaihuman.com/auth/enrol` within 15 min, enter the value, add a passkey, "Done, log out", then
   `fly secrets unset -a kaihuman-email AUTH_ENROLL`. Using it ends every session.
   Rollback: none needed; the unset is the cleanup.
7. **Fly, GitHub, Cloudflare accounts**: 2FA with a hardware key; each of them equals mailbox access.

If you are locked out:

- Token still set: log in with the token on `/login`.
- Token unset: break-glass. `fly secrets set -a kaihuman-email AUTH_ENROLL=<new value>` restarts the app,
  which opens the 15 min window; open `/auth/enrol` and enter the value. Window already over:
  `fly machine restart -a kaihuman-email` (or any deploy) opens a new one. A value works once (its SHA-256 is
  kept); use a new value next time. Unset it right afterwards.
- Fly access lost too: read and send mail on gmail.com; this app is a client, Gmail is the store.

## v18 calendar

Editing Google Calendar from the app (`/calendar`, `g k`). Until these are done the view is read-only
(iCal URL) or off.

Shortcut: `PROJECT=<gcloud project> bash scripts/calendar-setup.sh https://<origin>` enables the API, prints
console links for steps 2-3, reads the client id / secret (hidden) and sets the three Fly secrets of step 4
(`fly secrets import`); steps 5-6 stay manual. Re-running rotates `CAL_TOKEN_KEY` (reconnect once).

1. Google Cloud console -> new project `email-calendar` -> "APIs & Services" -> "Library" -> enable "Google Calendar API".
2. "Google Auth Platform" (OAuth consent screen): user type External; app name, support and contact mail = the Gmail address.
   "Data access" -> add scope `.../auth/calendar.events.owned`. "Audience" -> "Publish app" (status "In production"; no
   verification request needed for own use). In "Testing" the connection dies every 7 days.
3. "Clients" -> "Create client" -> type "Web application" -> authorized redirect URI
   `https://<the origin you open the app at>/calendar/oauth/callback` (add `http://127.0.0.1:8099/calendar/oauth/callback` for
   local runs). Copy client id and secret into a password manager, not into chat or the repo.
4. `fly secrets set -a kaihuman-email GOOGLE_CLIENT_ID=... GOOGLE_CLIENT_SECRET=... CAL_TOKEN_KEY="$(openssl rand -base64 32)"`.
5. Config: `[calendar] enabled = true` and `public_origin = "https://<origin>"` (used to build the redirect URI; never taken
   from the `Host` header); apply with the usual `EMAIL_CONFIG_TOML` secret.
6. Open the app -> `g k` -> "Connect Google Calendar" -> approve (one "Google hasn't verified this app" screen: Advanced ->
   continue). Optional afterwards: unset `GOOGLE_REFRESH_TOKEN` and `GOOGLE_CALENDAR_ICAL_URL`.

Fallback: if Google refuses the scope `calendar.events.owned` (consent error / `invalid_scope`), change
`calendar/oauth.rs::SCOPE` to `https://www.googleapis.com/auth/calendar.events`, add that scope in step 2 instead, and
redeploy; reconnect afterwards (a stored account with another scope is refused).


## Agent API

1. `PROXY_SECRET` set in Pages and Fly (no change if already set). The new Pages Function signs requests instead of sending the secret; after the deploy check that a direct call to Fly is refused: `curl -si -X POST https://kaihuman-email.fly.dev/mcp` -> 404. Rotate `PROXY_SECRET` once (Pages and Fly) if the old one was ever shared or logged.
2. Cloudflare: skip bot challenges for `/mcp`, `/oauth/token`, `/.well-known/oauth-*`; test with `curl` from outside.
3. Config: `[agent] enabled = true`, `anthropic_cidrs = [...]` (copy the published Anthropic ranges); apply with `fly secrets set -a kaihuman-email EMAIL_CONFIG_TOML="$(cat config.toml)"`. No new secret.
4. Have a passkey; open `/security/agents`; create a client; copy id and secret (once).
5. Claude: custom connector `https://mail.kaihuman.com/mcp` with id and secret; press Connect, then connect in Claude within 10 minutes; tick only needed scopes.
6. Drill: `whoami`, Pause (503), resume, revoke the grant (401).
7. Headless agent: personal token (1-7 days, only your own addresses or Anthropic's ranges; a new address notifies you) to a 0600 file, `EMAIL_AGENT_TOKEN_FILE`.
8. Not yet checked: a run against the real deploy and Claude.ai (the mock e2e does not cover the Pages Function).

## Mobile

Pairing a phone (WP-S2; code `db/devices.rs`, `web/api/{pair,device}.rs`, `/security` "Phones"):

1. Open `/security`, confirm with your passkey ("Confirm with passkey"; pairing needs the step-up window like passkey
   changes), then "Add a phone". The page shows an 8-character code (`ABCD-EFGH`, no 0 / O / 1 / I / L), its expiry
   (10 minutes) and the link `<base_url>#<code>`. The code is shown once and stored only as its SHA-256; making a
   new code voids the old one; 5 wrong tries void it; `/api/v1/pair` takes one attempt per second (global).
2. In the app, type the code (or open the link on the phone). The app gets a 256-bit token (Keychain); the server keeps
   only its SHA-256 in `devices`. The token works only under `/api/v1/` (a browser cookie never does).
3. Remove a phone: `/security` -> Phones -> Revoke (step-up needed); the row goes, the token stops at once. A phone
   unused for 90 days is dropped. "Revoke all sessions" ends browser sessions only; phones stay paired, and so does the `AUTH_ENROLL` break-glass: after a suspected compromise, revoke every phone under Phones by hand.

APNs (push; code `server/src/push/apns.rs`, sent by `push::run_dispatcher` next to Web Push):

1. Apple Developer -> Certificates, Identifiers & Profiles -> Keys -> "+": enable "Apple Push Notifications service
   (APNs)", download the `.p8` once (Apple keeps no copy) and note its Key ID; the Team ID is under Membership.
2. `fly secrets set -a kaihuman-email APNS_KEY="$(cat AuthKey_<KEYID>.p8)"` (PEM as is, or the DER as base64), then
   delete the local file. The key stays in Fly secrets only.
3. Config: `[push] apns_key_env = "APNS_KEY"`, `apns_key_id = "<Key ID>"`, `apns_team_id = "<Team ID>"`,
   `apns_topic = "<bundle id>"` (default `com.kaihuman.mail`). With `apns_key_env` empty APNs is off; a set but
   incomplete / unreadable config is logged once at start and APNs stays off (Web Push is unaffected).
4. The phone picks the host: `apns_env` `sandbox` (development builds) or `production` (TestFlight / App Store). A
   410 drops that phone's token (it stays paired); other errors (e.g. 400 `BadDeviceToken` for a sandbox token sent to production) show as the phone's last push error.
5. Real delivery is a device check (alert with sender + subject, or "New mail" with "Hide content"; badge; tap opens the
   thread). Rotation: create a second key in Apple Developer, update `APNS_KEY` and `apns_key_id`, restart, check a
   push, then revoke the old key.
