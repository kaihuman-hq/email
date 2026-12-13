#!/usr/bin/env bash
# Build the iOS app on EAS and send it to TestFlight in one go.
#   scripts/testflight.sh            (extra args go to `eas build`, e.g. --clear-cache)
# Needs: Node, pnpm, an Expo account, an Apple Developer account, the app in App Store Connect.
# First run: EAS asks for your Apple login and creates the signing certificate + profile.
set -euo pipefail
cd "$(dirname "$0")/../mobile"

eas() { npx --yes eas-cli "$@"; }

if grep -q '_PLACEHOLDER' eas.json; then
  echo "Fill these in mobile/eas.json (submit.production.ios) first:" >&2
  echo "  appleId     = your Apple login email" >&2
  echo "  ascAppId    = App Store Connect > your app > App Information > Apple ID (a number)" >&2
  echo "  appleTeamId = developer.apple.com > Membership > Team ID" >&2
  exit 1
fi

echo "== install, test, typecheck"
pnpm install --frozen-lockfile
pnpm test
pnpm typecheck

echo "== Expo login"
eas whoami >/dev/null 2>&1 || eas login

if grep -q 'EAS_PROJECT_ID_PLACEHOLDER' app.json; then
  echo "== link the Expo project (writes extra.eas.projectId into app.json)"
  node -e '
    const fs = require("fs");
    const a = JSON.parse(fs.readFileSync("app.json", "utf8"));
    delete a.expo.extra.eas.projectId;
    fs.writeFileSync("app.json", JSON.stringify(a, null, 2) + "\n");
  '
  eas init
  echo "   app.json now has the project id: commit it."
fi

echo "== build on EAS and submit to TestFlight"
eas build --platform ios --profile production --auto-submit "$@"

echo "Done. Apple processes the build (10-30 min), then it shows in App Store Connect > TestFlight."
