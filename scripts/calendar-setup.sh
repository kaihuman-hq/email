#!/usr/bin/env bash
# Google Calendar setup for kaihuman-email (owner step, run locally).
# Needs: gcloud (logged in), fly, openssl. Usage:
#   PROJECT=<existing gcloud project> bash scripts/calendar-setup.sh [origin]
# Without PROJECT a new project is created. Re-running rotates CAL_TOKEN_KEY (reconnect once afterwards).
set -euo pipefail
ORIGIN="${1:-https://mail.kaihuman.com}"
APP="${FLY_APP:-kaihuman-email}"
PROJECT="${PROJECT:-email-calendar-$RANDOM}"

gcloud projects describe "$PROJECT" >/dev/null 2>&1 || gcloud projects create "$PROJECT" --name=email-calendar
gcloud services enable calendar-json.googleapis.com --project "$PROJECT"

C="https://console.cloud.google.com/auth"
cat <<TXT
Do these in the browser (Google has no API for them):
1. $C/branding?project=$PROJECT   app name, support + contact mail (skip if set)
2. $C/audience?project=$PROJECT   External, then "Publish app" (In production = no 7-day expiry)
3. $C/scopes?project=$PROJECT     add https://www.googleapis.com/auth/calendar.events.owned
4. $C/clients/create?project=$PROJECT   new client, type "Web application", redirect URI:
   $ORIGIN/calendar/oauth/callback
TXT
read -rp  "Client ID: " CID
read -rsp "Client secret (hidden): " CSEC; echo
printf 'GOOGLE_CLIENT_ID=%s\nGOOGLE_CLIENT_SECRET=%s\nCAL_TOKEN_KEY=%s\n' \
  "$CID" "$CSEC" "$(openssl rand -base64 32)" | fly secrets import -a "$APP"
echo "Last step: add  public_origin = \"$ORIGIN\"  under [calendar] in config.toml and apply EMAIL_CONFIG_TOML."
