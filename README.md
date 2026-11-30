# email

Single-binary personal web email client: Gmail IMAP (App Password) as mail store,
custom-domain sending through Cloudflare Email / Resend / AWS SES, SQLite FTS5 search,
HTMX + SolidJS islands UI. Spec: [`docs/spec.md`](docs/spec.md). Phase 1 contract:
[`docs/phase1-plan.md`](docs/phase1-plan.md).

## Layout

| Path | Content |
| :--- | :--- |
| `server/` | Rust crate `email-server`, binary `email` (module tree per spec §6) |
| `server/migrations/` | SQL migrations, embedded and applied on startup |
| `web/` | App frontend (Vite + pnpm), built to `web/dist`, embedded in the binary |
| `landing/` | Landing page (cascivo-web SSG) |
| `deploy/` | `Dockerfile`, `fly.toml` |
| `config.example.toml` | Annotated config; copy to `config.toml` |
| `docs/` | Spec, plan, notes |

Server modules: `config` (TOML + `*_env` secrets), `db` (SQLite WAL, migrations,
threads/FTS5, sender rules, outbox), `imap` (sync + IDLE), `sender` (providers,
MIME), `triage`, `kaihuman`, `web` (axum, SSE, maud).

## Run locally

Needs Rust 1.97 (pinned in `rust-toolchain.toml`).

```sh
cp config.example.toml config.toml   # edit gmail.username, identities, providers
export APP_TOKEN=change-me GMAIL_APP_PASSWORD=xxxx   # plus provider keys you use
cargo run -p email-server            # serves on server.bind, DB at server.db_path
curl localhost:8080/healthz
```

Config source order: env `EMAIL_CONFIG_TOML` (full TOML text, used on Fly), else
the file at `EMAIL_CONFIG` (default `./config.toml`). Log level: `RUST_LOG`
(default `info`). Providers with a missing secret are disabled with a warning.

## Quality gate

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
