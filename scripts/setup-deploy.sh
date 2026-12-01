#!/usr/bin/env bash
# One-time production setup for kaihuman-email. Run from anywhere on your own machine.
# Needs: fly (logged in), gh (logged in), openssl. Secrets are read hidden and never echoed.
# Safe to re-run: it overwrites the same secrets.
set -euo pipefail

APP=kaihuman-email
REPO=kaihuman-hq/email
PR=2
CF_ACCOUNT_ID=c430a723c51b64c2590dacae45b16cc0

die() { echo "error: $*" >&2; exit 1; }
ask() { local v; read -r -p "$1${2:+ [$2]}: " v; echo "${v:-${2:-}}"; }
secret() { local v; read -r -s -p "$1: " v; echo >&2; [ -n "$v" ] || die "$1 is empty"; echo "$v"; }

for c in fly gh openssl; do command -v "$c" >/dev/null || die "missing '$c' (see docs/deploy.md)"; done
fly auth whoami >/dev/null 2>&1 || die "run: fly auth login"
gh auth status >/dev/null 2>&1 || die "run: gh auth login"

echo "== Gmail"
GMAIL_USER=$(ask "Gmail address")
GMAIL_APP_PASSWORD=$(secret "Gmail app password (16 letters)" | tr -d ' ')

echo "== Sending identities (From addresses). Providers: gmail (default, Gmail SMTP) | cf | resend | ses"
IDENTITIES="" USED=" "
while :; do
  EMAIL=$(ask "From address (empty = done)")
  [ -z "$EMAIL" ] && break
  [[ $EMAIL == ?*@?*.?* ]] || { echo "'$EMAIL' is not an email address; try again (empty = done)" >&2; continue; }
  NAME=$(ask "Display name" "${NAME:-}")
  PROV=$(ask "Provider (gmail/cf/resend/ses)" "gmail")
  case "$PROV" in gmail|cf|resend|ses) ;; *) die "unknown provider $PROV";; esac
  DEF=false; [ -z "$IDENTITIES" ] && DEF=true
  IDENTITIES+=$'\n'"[[identities]]"$'\n'"email = \"$EMAIL\""$'\n'"name = \"$NAME\""$'\n'"provider = \"$PROV\""$'\n'"default = $DEF"$'\n'
  USED+="$PROV "
done
# No identity entered: the server defaults to your Gmail address via Gmail SMTP.

PROVIDERS="" SECRETS=()
if [[ $USED == *" cf "* ]]; then
  PROVIDERS+=$'\n[providers.cf]\ntype = "cloudflare"\naccount_id = "'"$CF_ACCOUNT_ID"$'"\napi_token_env = "CF_EMAIL_TOKEN"\n'
  SECRETS+=("CF_EMAIL_TOKEN=$(secret 'Cloudflare Email Sending API token')")
fi
if [[ $USED == *" resend "* ]]; then
  PROVIDERS+=$'\n[providers.resend]\ntype = "resend"\napi_key_env = "RESEND_API_KEY"\n'
  SECRETS+=("RESEND_API_KEY=$(secret 'Resend API key')")
fi
if [[ $USED == *" ses "* ]]; then
  SES_HOST=$(ask "SES SMTP host" "email-smtp.eu-central-1.amazonaws.com")
  PROVIDERS+=$'\n[providers.ses]\ntype = "ses_smtp"\nhost = "'"$SES_HOST"$'"\nport = 587\nusername_env = "SES_SMTP_USER"\npassword_env = "SES_SMTP_PASS"\n'
  SECRETS+=("SES_SMTP_USER=$(secret 'SES SMTP username')" "SES_SMTP_PASS=$(secret 'SES SMTP password')")
fi

echo "== kaihuman (optional)"
KH=""
if [ "$(ask "Enable kaihuman webhook? (y/n)" "n")" = y ]; then
  KH_URL=$(ask "kaihuman webhook URL")
  KH=$'\n[kaihuman]\nenabled = true\nwebhook_url = "'"$KH_URL"$'"\napi_token_env = "KAIHUMAN_API_TOKEN"\n'
  SECRETS+=("KAIHUMAN_API_TOKEN=$(secret 'kaihuman API token')")
fi

echo "== Cloudflare Pages deploy token"
CLOUDFLARE_API_TOKEN=$(secret "Cloudflare API token (Pages: Edit)")

CONFIG=$(cat <<EOF
[server]
base_url = "https://mail.kaihuman.com"

[gmail]
username = "$GMAIL_USER"
sync_months_back = 12
$PROVIDERS$IDENTITIES$KH
EOF
)

APP_TOKEN=$(openssl rand -hex 32)

echo "== Setting Fly secrets on $APP (staged, applied on first deploy)"
{
  printf 'GMAIL_APP_PASSWORD=%s\n' "$GMAIL_APP_PASSWORD"
  printf 'APP_TOKEN=%s\n' "$APP_TOKEN"
  printf 'EMAIL_CONFIG_TOML="""%s"""\n' "$CONFIG"
  for s in ${SECRETS[@]+"${SECRETS[@]}"}; do printf '%s\n' "$s"; done
} | fly secrets import -a "$APP" --stage

echo "== Setting GitHub Actions secrets on $REPO"
fly tokens create deploy -a "$APP" -x 8760h | gh secret set FLY_API_TOKEN -R "$REPO"
printf '%s' "$CLOUDFLARE_API_TOKEN" | gh secret set CLOUDFLARE_API_TOKEN -R "$REPO"
gh secret set CLOUDFLARE_ACCOUNT_ID -R "$REPO" --body "$CF_ACCOUNT_ID"

echo "== Deploy"
if [ "$(gh pr view "$PR" -R "$REPO" --json state -q .state)" = OPEN ] &&
   [ "$(ask "Merge PR #$PR now (deploys server + app)? (y/n)" "y")" = y ]; then
  gh pr merge "$PR" -R "$REPO" --merge
  gh workflow run deploy-landing.yml -R "$REPO" --ref main
else
  for w in deploy-server deploy-web deploy-landing; do gh workflow run "$w.yml" -R "$REPO" --ref main; done
fi

cat <<EOF

Done. Save this login token in your password manager (shown once):

  APP_TOKEN = $APP_TOKEN

Watch deploys:  gh run list -R $REPO --limit 5
Then open:      https://mail.kaihuman.com  (landing: https://email.kaihuman.com)
Backend health: https://$APP.fly.dev/healthz
EOF
