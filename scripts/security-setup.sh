#!/usr/bin/env bash
# Owner steps after the security PR (docs/security/owner-steps.md). Run on your own machine.
# Needs: fly + gh logged in, openssl; `proxy` also needs pnpm (`pnpm install` in web/ once).
# Secret values go through stdin (fly secrets import, gh secret set, wrangler), never into argv or logs.
# Usage: scripts/security-setup.sh <step>   (no step = list)
set -euo pipefail

APP=kaihuman-email
REPO=kaihuman-hq/email
CF_ACCOUNT_ID=c430a723c51b64c2590dacae45b16cc0
PAGES_APP=email-app
URL=https://mail.kaihuman.com
ROOT=$(cd "$(dirname "$0")/.." && pwd)

die() { echo "error: $*" >&2; exit 1; }
yes_or_stop() { local v; read -r -p "$1 (y/n): " v; [ "$v" = y ] || die "stopped"; }
hidden() { local v; read -r -s -p "$1: " v; echo >&2; [ -n "$v" ] || die "$1 is empty"; printf '%s' "$v"; }
need() { for c in "$@"; do command -v "$c" >/dev/null || die "missing '$c'"; done; }
fly_set() { fly secrets import -a "$APP"; }  # reads NAME=VALUE lines from stdin; restarts the app

status() {
  need fly curl
  echo "== Fly secret names (values are never shown)"; fly secrets list -a "$APP"
  echo "== Health"; curl -fsS "$URL/healthz" && echo
}

snapshot() {
  need fly
  local vol; vol=$(fly volumes list -a "$APP" --json | grep -o '"id": *"vol_[^"]*"' | head -1 | grep -o 'vol_[^"]*')
  [ -n "$vol" ] || die "no volume found"
  fly volumes snapshots create "$vol" -a "$APP"
  echo "Snapshot started for $vol. List: fly volumes snapshots list $vol"
}

github_env() {
  need fly gh
  echo "== Environment 'production' (deploys from main only)"
  gh api -X PUT "repos/$REPO/environments/production" --input - >/dev/null <<'EOF'
{"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}
EOF
  gh api -X POST "repos/$REPO/environments/production/deployment-branch-policies" \
    -f name=main -f type=branch >/dev/null 2>&1 || true  # exists already = fine
  echo "== New Fly deploy token, 90 days (set a calendar reminder)"
  fly tokens create deploy -a "$APP" -x 2160h | gh secret set FLY_API_TOKEN -R "$REPO" --env production
  echo "Cloudflare token: dash.cloudflare.com > API Tokens > create one with Pages Edit on $PAGES_APP and email-landing only."
  hidden "New Cloudflare API token" | gh secret set CLOUDFLARE_API_TOKEN -R "$REPO" --env production
  gh secret set CLOUDFLARE_ACCOUNT_ID -R "$REPO" --env production --body "$CF_ACCOUNT_ID"
  yes_or_stop "Delete the old repo-level copies of these 3 secrets now?"
  for s in FLY_API_TOKEN CLOUDFLARE_API_TOKEN CLOUDFLARE_ACCOUNT_ID; do gh secret delete "$s" -R "$REPO" || true; done
  echo "Done. Revoke the old Fly token: fly tokens list -a $APP, then fly tokens revoke <id>. Delete the old CF token in the dashboard."
}

proxy() {
  need fly gh openssl pnpm
  local v; v=$(openssl rand -hex 32)
  echo "== 1/3 Pages secret PROXY_SECRET on $PAGES_APP"
  printf '%s' "$v" | (cd "$ROOT/web" && CLOUDFLARE_ACCOUNT_ID=$CF_ACCOUNT_ID pnpm exec wrangler pages secret put PROXY_SECRET --project-name "$PAGES_APP")
  echo "== 2/3 Redeploy Pages so the function picks it up"
  gh workflow run deploy-web.yml -R "$REPO" --ref main
  sleep 8
  gh run watch -R "$REPO" "$(gh run list -R "$REPO" --workflow deploy-web.yml -L 1 --json databaseId -q '.[0].databaseId')" --exit-status
  yes_or_stop "Open $URL now. Does the app load and work?"
  echo "== 3/3 Same value on Fly (restarts the app)"
  printf 'PROXY_SECRET=%s\n' "$v" | fly_set
  echo "Done. Direct calls to $APP.fly.dev now get 404 (except /healthz). Rollback: fly secrets unset -a $APP PROXY_SECRET"
}

token_off() {
  need fly
  echo "Only after 1-2 weeks of passkey + password logins, with 2 passkeys on /security."
  yes_or_stop "Both passkeys and the password tested in a private window?"
  fly secrets unset -a "$APP" APP_TOKEN
  echo "Done. Log in with passkey + password. /security should show 'Token login: off'. Rollback: $0 token-on"
}

token_on() {
  need fly openssl
  local v; v=$(openssl rand -hex 32)
  printf 'APP_TOKEN=%s\n' "$v" | fly_set
  printf '\nNew login token (shown once, put it in your password manager):\n\n  %s\n\n' "$v"
}

break_glass() {
  need fly openssl
  local v; v=$(openssl rand -hex 32)
  printf 'AUTH_ENROLL=%s\n' "$v" | fly_set
  printf '\nEnrol code (works once, for 15 min from app start):\n\n  %s\n\n' "$v"
  echo "Open $URL/auth/enrol, enter it, add a passkey, click 'Done, log out'."
  echo "This ends every session. Then run: $0 break-glass-off"
}

break_glass_off() { need fly; fly secrets unset -a "$APP" AUTH_ENROLL; echo "Done."; }

case "${1:-}" in
  status) status ;;
  snapshot) snapshot ;;
  github-env) github_env ;;
  proxy) proxy ;;
  token-off) token_off ;;
  token-on) token_on ;;
  break-glass) break_glass ;;
  break-glass-off) break_glass_off ;;
  *) cat <<EOF
Steps (order: docs/security/owner-steps.md):
  status           Fly secret names + health
  snapshot         Fly volume snapshot (before the first deploy of the PR)
  github-env       'production' environment, new 90-day Fly token, scoped CF token, drop repo-level copies
  proxy            PROXY_SECRET: Pages first, redeploy, then Fly
  token-off        remove APP_TOKEN (after 1-2 weeks of passkey logins)
  token-on         rollback: new APP_TOKEN, shown once
  break-glass      AUTH_ENROLL recovery (also the one-time drill); then break-glass-off
  break-glass-off  remove AUTH_ENROLL
EOF
  ;;
esac
