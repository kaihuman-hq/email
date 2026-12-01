# Phase 1 Plan (binding contract for all work sessions)

Spec: `docs/spec.md` (source of truth). This file records decisions + deviations. Do Phase 1 only.

## Decisions
- Repo bootstrapped with keelstack (`splice`, Rust template). If a keelstack step fails, mirror its layout by hand and note it in `docs/keelstack-notes.md`. Never run `hoist apply` or anything that changes GitHub/Cloudflare settings.
- Layout (monorepo):
  - `server/` — Rust crate `email-server`, binary `email`. Module tree exactly as spec §6 under `server/src/`. Migrations in `server/migrations/`.
  - `web/` — app frontend (Vite, pnpm). HTMX + cascivo `@cascivo/elements` (light-DOM, htmx-friendly) + `@cascivo/solid` islands + `@cascivo/themes`. Build -> `web/dist`, embedded in binary via `rust-embed` (single-binary fallback) AND deployed to Cloudflare Pages.
  - `landing/` — landing page built with `cascivo-web` (Rust SSG, `cargo install --git https://github.com/cascivo/cascivo cascivo-web`), deployed to Cloudflare Pages.
  - `deploy/` — `Dockerfile`, `fly.toml`. CI deploy workflows in `.github/workflows/`.
- Crates: `rusqlite` (feature `bundled`, FTS5 included) behind `Db` wrapper (`Arc<Mutex<Connection>>` + `tokio::task::spawn_blocking`); `maud` templates; `async-imap` (tokio runtime) + `tokio-rustls`/`webpki-roots`; `mail-parser`; `mail-builder`; `ammonia`; `reqwest` (rustls, json); `lettre` (tokio1-rustls, smtp, builder); `rust-embed`; `axum`; `tower-http`; `tracing` + `tracing-subscriber`; `thiserror`/`anyhow`; `serde`, `toml`, `uuid`, `async-trait`, `pulldown-cmark` (Markdown composer -> HTML). Use latest stable versions; pin in Cargo.lock.
- Config: `config.toml` path from `EMAIL_CONFIG` (default `./config.toml`); alternatively full TOML in env `EMAIL_CONFIG_TOML` (Fly). Secrets via `*_env`. Add `[server] db_path` (default `./data/mail.db`) and `[server] auth_token_env` (default `APP_TOKEN`). `config.example.toml` at repo root.
- Deployment: backend on Fly.io (volume at `/data`, bind `0.0.0.0:8080`). `web/` and `landing/` on Cloudflare Pages. `web/functions/[[path]].ts` is a Pages Function proxying backend routes to Fly (`BACKEND_URL` env) so the app is same-origin; `web/public/_routes.json` sends every path except static files to the Function (a backend path it skipped got the static `index.html` as a fragment).
- Auth (needed since Fly is public): single-user. `POST /login` with token == `APP_TOKEN` sets HttpOnly SameSite=Lax cookie; middleware guards all routes except `/login`, `/healthz`, static assets.
- Routes: exactly spec §8 paths (no `/api` prefix) + `/login`, `/healthz`.

## Shared contracts (owned by bootstrap; others extend, never rename)
- `server/src/lib.rs` exposes all modules; `main.rs` thin.
- `web::AppState { cfg: Arc<Config>, db: Db, senders: Arc<sender::SenderRegistry>, ui_tx: broadcast::Sender<UiEvent>, imap_tx: mpsc::Sender<ImapCommand> }`.
- `imap::ImapCommand` enum: `SetContainer { gm_thrid, uids: Vec<u32>, add: Vec<String>, remove: Vec<String> }`, `AppendSent { raw: Vec<u8>, outbox_id: String }` (+ oneshot ack where needed).
- `web::sse::UiEvent` enum (serde, tagged): `NewMail { gm_thrid }`, `ThreadUpdated { gm_thrid }`, `OutboxStatus { id, status }`.
- `sender::{OutgoingEmail, Attachment, SendResult, SendError, EmailSender, SenderRegistry, build_mime(&OutgoingEmail) -> Vec<u8>}` per spec §7.2.
- Phase 2/3 seams: `triage/ai.rs` and `kaihuman.rs` exist; `kaihuman::promote` is implemented in Phase 1 (deliverable 5), AI is a stub returning `None`.

## Outbox invariant
Row leaves `queued/sending` only when provider send AND IMAP APPEND both succeed (`sent`). Provider ok + APPEND failed -> status `sent_unarchived` with `last_error`, retried APPEND only (never re-send). Provider error -> backoff retry, `failed` after 5 attempts. Undo = `DELETE` while `queued` and `send_at > now`.

## Quality gate (every session, before push)
`cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` in `server/`; `pnpm build` in `web/` when touched. No warnings.
