# Deploy runbook

Three targets: backend on Fly.io, app and landing on Cloudflare Pages. CI deploys on push to `main` (path-filtered) or via manual dispatch.

## GitHub secrets
`CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_ACCOUNT_ID` (Pages edit), `FLY_API_TOKEN`.

## Backend (Fly app `email-server`)
One-time:
```
fly apps create email-server
fly volumes create data --size 1 --region iad -a email-server
fly secrets set -a email-server \
  GMAIL_APP_PASSWORD=... APP_TOKEN=... \
  EMAIL_CONFIG_TOML="$(cat config.toml)" \
  RESEND_API_KEY=... # plus CF / SES keys named in config.toml *_env
```
The image sets `EMAIL_BIND=0.0.0.0:8080` and `EMAIL_DB_PATH=/data/mail.db`; these env vars override `server.bind` and `server.db_path` from the TOML (blank values are ignored). Deploy: `fly deploy -c deploy/fly.toml --dockerfile deploy/Dockerfile .` (repo root). Health: `GET /healthz`.

## App (Cloudflare Pages `email-app`)
Create project `email-app` (direct upload). Set variable `BACKEND_URL=https://email-server.fly.dev` so `web/functions/[[path]].ts` proxies to Fly. The app is then same-origin; log in with `APP_TOKEN`.

## Landing (Cloudflare Pages `email-landing`)
Create project `email-landing`; it serves `landing/public`.

## DNS
- Landing: custom domain on `email-landing`, e.g. `example.com`.
- App: custom domain on `email-app`, e.g. `mail.example.com`.
- Fly host is not exposed to users; only Pages talks to it.
- Sending domains: add the SPF/DKIM/DMARC records your provider (Cloudflare Email / Resend / SES) gives you. Inbound: Cloudflare Email Routing forwards to Gmail.
