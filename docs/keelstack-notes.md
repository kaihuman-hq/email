# keelstack notes

Repo adopted with `splice adopt gh:keelstackhq/keelstack//hull/template-rust --ref v0.26.0` (base piece).
Lock: `.splice/`. Update later with `splice update`.

- Conflicts resolved by hand: `Cargo.toml` (members = `crates/*` + `server`), `.gitignore` (template + app entries).
- Toolchain now follows the template pin (`rust-toolchain.toml`).
- Pieces `rust-service`, `sqlite`, `fly` not added: `server/` already covers them per the spec (rusqlite + FTS5, own Dockerfile in `deploy/`).
- `bosun` / `hoist` not run: they change GitHub/Cloudflare settings. Owner runs `bosun adopt --owner <login>` and `bosun migrate --to autonomous` when ready.
