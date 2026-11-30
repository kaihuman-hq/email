# keelstack bootstrap notes

Bootstrap tried to render the repo with keelstack `splice` 0.26.0
(`pnpm dlx @keelstackhq/splice@0.26.0 adopt gh:keelstackhq/keelstack//hull/template-rust --ref v0.26.0 ...`).

**Result: not run.** The session sandbox refused to execute the `splice` package,
so nothing from the template was rendered. The container also had Node 22; keelstack
needs Node 24.

## What was mirrored by hand
- Root `Cargo.toml` workspace (`members = ["server"]`), `rust-toolchain.toml`, `.gitignore`.
- Gate commands match the template's verify skill subset: `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

## Not mirrored (template-owned files, add with a real `splice adopt` later)
`.claude/{agents,hooks,skills,settings.json}`, `.github/workflows/{ci,advisories,release,splice,system-check}.yml`,
`.config/nextest.toml`, `CLAUDE.md`, `AGENTS.md`, `deny.toml`, `pins.toml`, `renovate.json`,
`rustfmt.toml`, `scripts/*.mjs`, `docs/agents/*`, `system.toml`, `.splice/lock.toml`.

## To finish later (owner, on a machine with Node 24)
1. `pnpm dlx @keelstackhq/splice@0.26.0 adopt gh:keelstackhq/keelstack//hull/template-rust --ref v0.26.0 --dry-run --json`
2. Review the clashes (owned files such as `Cargo.toml` and `.gitignore` will differ). Then run it again without `--dry-run`.
   Do not use `--force` unless you name the files.
3. `bosun init --stack rust ...`. Mode "autonomous" is the top rung of the ladder
   (gatekeeper → steady → booster → autonomous) and is entered one rung per PR.
   It touches GitHub, so it is out of scope for agent sessions.
