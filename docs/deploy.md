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

## Notifications / Web Push (v11-c)
- Nothing to set: a VAPID key is generated on first start and kept in SQLite (`app_kv.vapid_pkcs8`). Optional `[push]` in the TOML: `enabled` (default true), `subject` (default `mailto:<gmail>`), `vapid_key_env` (env var holding a base64url PKCS#8 P-256 key, e.g. a Fly secret). Changing the key invalidates existing browser subscriptions (turn push off/on in the bell popover).
- `/sw.js` must be served by Pages (it is excluded in `web/public/_routes.json`); `/events` goes through the Pages Function with `Cache-Control: no-cache, no-transform`.
- Fly needs outbound HTTPS to push services (fcm.googleapis.com, updates.push.services.mozilla.com, web.push.apple.com); no inbound change.

## DNS / mail
- The Fly host is not shown to users; only Pages talks to it.
- Default sending is Gmail SMTP (smtp.gmail.com:587, same app password); Gmail files the mail in Sent and the app skips its own IMAP APPEND. No DNS needed.
- Optional own sending domains: add the SPF/DKIM/DMARC records your provider (Cloudflare Email / Resend / SES) gives you. Inbound: Cloudflare Email Routing forwards to Gmail.

## Local demo / mock mode (v12)

Fake data on an in-memory DB, nothing is synced or sent. Mock mode skips the login (design review):

```bash
(cd web && pnpm install && pnpm build)
DEMO_MOCK=1 cargo run -p email-server --example demo   # or: ... --example demo -- --mock
# open http://127.0.0.1:8099 (DEMO_ADDR to change)
```

Without `DEMO_MOCK` the demo asks for a token: `DEMO_TOKEN=demo cargo run -p email-server --example demo`.
