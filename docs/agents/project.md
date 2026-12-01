# Project notes

Notes for AI agents that are specific to this repository. `CLAUDE.md` imports this file; edit it
freely, template updates never touch it.

- What this project is: single-binary personal web email client (Gmail IMAP store + Cloudflare/Resend/SES sending). Spec: `docs/spec.md`; Phase 1 decisions: `docs/phase1-plan.md`.
- Commands beyond the CI steps in `AGENTS.md`: `pnpm install && pnpm build` in `web/` (embedded via rust-embed); `cascivo-web build landing --out landing/dist`; run server with `EMAIL_CONFIG=config.toml cargo run -p email-server`.
- Conventions and decisions: crate `server/` (binary `email`); backend on Fly.io (`deploy/`), `web/` + `landing/` on Cloudflare Pages; outbox never re-sends after provider success (`sent_unarchived` = APPEND pending).
- Workflow backend (stacks, needs-action, labels, spam, smart rules): `docs/workflow-api.md`; every local action is mirrored to Gmail via `ImapCommand::SetLabels` / `SetFlags`.
- Phase 3: AI (`triage/ai.rs`) is optional and never on the sync path (worker `run_worker` + on-demand routes, cache `ai_cache` keyed by latest gm_msgid); `.ics` text stored in `message_ics` at ingest (`ics.rs`), RSVP goes through the outbox; agenda in `calendar/`. Phase 3 routes/markup live in `web/ai_routes.rs` + `web/ai_templates.rs` (fragments render empty when the feature is off).
  Known gaps: RSVP `.ics` goes out as an attachment (Gmail applies it; Outlook wants an inline `text/calendar` alternative part, needs a `build_mime`/provider change); agenda "Today" uses the UTC date and events keep their own offsets.

- UX v3: quick preview (`v`) renders the sanitized HTML in the same sandboxed iframe as the thread view (`message_frame` in `templates.rs`); blocked remote images show a banner (`i` or click loads them; "always from this sender" is a localStorage list in `images.ts`). Recipient autocomplete: `GET /contacts/suggest?q=` (`db/contacts.rs`, sent-to weighs 5x, own identities excluded) + `islands/recipients.ts`; compose has a Bcc field.
- On-device AI (`web/src/local-ai/`, Chrome Gemini Nano; feature-detected, hidden when unavailable, nothing leaves the browser, download progress shown). Fits small models: short-context, constrained-output, low-stakes tasks. Shipped: thread TL;DR (Summarizer `tldr`), quick replies (Prompt API, JSON-schema constrained, 3 replies, click fills reply form), suggest existing label (Prompt API, `enum` of labels + `none`), compose Shorter/Friendlier/More formal (Rewriter, selection or whole draft, undo). Not worth it on Nano: long-thread summaries beyond ~6k chars (we truncate newest-biased), factual extraction, free-form replies that must commit to dates/amounts, non-English. Candidates later: subject suggestion (Writer), proofread (Proofreader), translate (Translator).
- UX v4-b: `gmail_smtp` provider is the default sender; Dev view `/dev` + `[dev]` config + smart-rule `move_to_dev`; export routes `/export/*`; plain-words smart rules on-device (`web/src/local-ai/rule.ts`, preview fills the editor, never saves); sender rules view `GET /rules?q&domain&decision&group=domain` + `POST /rules/bulk` (`web/rules_routes.rs`, `rules_templates.rs`, `web/src/rules.ts`; old `routes::rules_view`/`templates::rules_view` are unused).

## Blocked

Release hook: `scripts/release-pre.sh` (seed) runs in the `publish` job before `hoist release publish
--assets dist`, with `dist/` downloaded and Node 24 ready (setup, builds). It runs with publish rights
(environment `release`, `id-token: write`): treat it like `release.yml`, which agents may not edit; the
guard hook blocks agent writes to both and a change to it needs the owner's approval. Install there with
`--ignore-scripts` (any command in it can request an id token).

Human steps before the first release (`release.yml`, hoist):

- Create the `splice-bot` and `release-pr` environments (Settings → Environments) with Deployment
  branches = Selected → `main` BEFORE moving `SPLICE_BOT_TOKEN` / `HOIST_RELEASE_TOKEN` into them
  (a first run auto-creates an unprotected environment); delete any repository-level copies.
- Remove `publish = false` from each crate to release, add its `[publish]` table to
  `crates/<name>/hoist.toml`, and set a license.
- `hoist apply --area release` (creates the `release` environment), then set the repository
  variable `HOIST_RELEASE` to `enabled`.
- After the first tag: `hoist release bootstrap` locally (first crates.io publish) and a crates.io
  trusted publisher (this repo, `release.yml`, environment `release`) for each crate.
