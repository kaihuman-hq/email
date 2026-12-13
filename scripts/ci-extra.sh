#!/usr/bin/env bash
# Repo-specific CI checks. CI runs this last, as `bash scripts/ci-extra.sh`, only when the change
# is not docs-only or unaffected. Keep it fast; a non-zero exit fails CI. Delete the file to opt out.
set -euo pipefail

# Web pure-logic unit tests (node:test with type stripping; no install needed).
node --test web/src/*.test.ts web/src/calendar/*.test.ts web/src/local-ai/*.test.ts

# Mobile app pure-logic tests (same runner; no install needed for these).
node --test mobile/src/*-core.test.ts mobile/src/*/*-core.test.ts

# Supply chain: every workflow `uses:` is pinned to a 40-hex commit sha. Local `./` actions and
# lines marked `owner-pin-pending` are exempt (the owner pins those: docs/security/owner-steps.md).
unpinned=$(grep -rnE '^\s*-?\s*uses:' .github/workflows | grep -vE 'uses:\s*\./' | grep -vE '@[0-9a-f]{40}(\s|$)' | grep -v 'owner-pin-pending' || true)
if [ -n "$unpinned" ]; then
  echo "workflow actions not pinned to a commit sha:" >&2
  echo "$unpinned" >&2
  exit 1
fi

# npm advisories: high/critical findings fail. Rust advisories are checked by the CI deny step
# (`node scripts/deny.mjs`, which merges the dated ignores in deny.local.toml); a raw
# `cargo deny check advisories` here would skip those ignores.
if command -v pnpm >/dev/null && [ -f web/pnpm-lock.yaml ]; then
  (cd web && pnpm audit --prod --audit-level high)
fi
