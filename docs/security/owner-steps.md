# Owner steps (security round 3)

## WS-D (deploy, CI, supply chain, container)

Done in code: D1 (three deploy workflows: SHA pins where a sha was known, `permissions: contents: read`,
`persist-credentials: false`, `environment: production`, run only after `ci` succeeded on that SHA via
`workflow_run`, or manually), D2 wrangler (exact devDependency `3.114.17`, `pnpm exec wrangler`), D3
(`.dockerignore`, digest-pinned base images, non-root `app` uid 10001 via `deploy/entrypoint.sh`, DB file
mode 0600), D4 (`pnpm audit --prod --audit-level high`, `cargo deny check advisories` in
`scripts/ci-extra.sh`; the same script fails on a `uses:` without a 40-hex sha).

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
