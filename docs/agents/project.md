# Project notes

Notes for AI agents that are specific to this repository. `CLAUDE.md` imports this file; edit it
freely, template updates never touch it.

- What this project is: single-binary personal web email client (Gmail IMAP store + Cloudflare/Resend/SES sending). Spec: `docs/spec.md`; Phase 1 decisions: `docs/phase1-plan.md`.
- Commands beyond the CI steps in `AGENTS.md`: `pnpm install && pnpm build` in `web/` (embedded via rust-embed); `cascivo-web build landing --out landing/dist`; run server with `EMAIL_CONFIG=config.toml cargo run -p email-server`.
- Conventions and decisions: crate `server/` (binary `email`); backend on Fly.io (`deploy/`), `web/` + `landing/` on Cloudflare Pages; outbox never re-sends after provider success (`sent_unarchived` = APPEND pending).
- Workflow backend (stacks, needs-action, labels, spam, smart rules): `docs/workflow-api.md`; every local action is mirrored to Gmail via `ImapCommand::SetLabels` / `SetFlags`.

## Rules that came out of past work

Each one was paid for once. The reason is in the topic file named in brackets.

- `app.js` stays under 255 KB (`web/e2e/v21-measure.mjs`): new browser features are lazy chunks (`late.ts`,
  `islands/mount.ts::lazy`). [speed]
- Message frames never get `allow-scripts`, and mail HTML reaches a frame only sanitized. [reader]
- Only the demo example serves the app without login; no config key may turn that on. [rounds]
- Agents have no send path: `request_send` flags a draft, the owner sends. [security-and-agents]
- Secret values are never rendered, only the env names and whether they are set. [compose]
- Gmail label and flag changes, moves and APPENDs are rows (`imap_queue`, `imap_jobs`) written before the
  worker is woken; if the insert fails, the action fails. [mail-sync]
- A `NO` from Gmail is not an empty result: use `client::uid_search_checked`. [mail-sync]
- AI is optional: hidden when unavailable, never on the sync path. [ai]
- New migration = next free number in `server/src/db/mod.rs`. [mail-sync]
- The server has no time zone: the browser computes times or sends `tzo`. [triage]
- Lists page by keyset, never by offset. Markup built in the browser must survive a list morph
  (`motion.ts::keepClientParts`). [lists]
- A new key is a row in `web/src/keymap.json`; help and hints read it. [calendar-and-keys]
- No `:has()` on the app's root elements or on the cursor (`.selected`): set a class where the state changes
  (`web/src/css-guard.test.ts`). [speed]
- CSS never selects `#list` or `#threads` (kept views move those ids): use `.list-view` / `.threads`; code
  that means the view on screen queries inside `#list` (`web/src/view-park.ts`). [speed]
- Sizes and colors change through the tokens in `web/src/app.css`, not per element. Lime is for the one main
  button of a surface; phones (720px and below) have their own layout. [look]
- Mobile logic goes into pure `*-core.ts` files with `node --test`. If pnpm refuses a package as too new, wait;
  do not bypass `minimumReleaseAge`. [mobile]
- Offline: a new own write that may wait offline is a `queueable()` URL (`web/src/offline-core.ts`);
  every `/send` carries a `client_key`; sign-out answers carry `Clear-Site-Data`. [offline]
- E2e scripts change the demo's data: start a fresh demo for each. Screenshot scripts write into `docs/design/`;
  restore what you did not mean to change. [rounds]

## Tried or rejected already

Propose or do these again only with new facts, and give the recorded reason when someone asks for one.

- Starting the overview, today, zen, categories, calendar or settings code only after the first paint: measured, no
  gain. [speed]
- `webauthn-rs`: about 140 more crates and `rsa` with an unfixed advisory. [security-and-agents]
- CalDAV for Google Calendar: needs OAuth, takes no app password. [calendar-and-keys]
- Blue-green deploys on Fly: the one volume attaches to one machine. [lists]

The list is short on purpose. Before you say yes or no to any other proposal, search the topic files for it:
the answer may be measured already.

## Past work: search before you change something

What was built, why, and the known gaps are in `docs/notes/<topic>.md`: `ai`, `calendar-and-keys`, `compose`,
`integrations`, `lists`, `look`, `mail-sync`, `mobile`, `offline`, `reader`, `rounds` (studies, merges, mock mode), `search`,
`security-and-agents`, `speed`, `triage`, `views`. They are not loaded; look there before changing an area:

```bash
grep -n '^## ' docs/notes/<topic>.md                      # when you know the area
npx docspack@1.5.0 index --repo                           # once per session
npx docspack@1.5.0 recall --name repo-docs "<question>"   # when you do not; one call at a time
```

After your work, add an entry to the topic file, under a `## ` heading in the words someone would search
for. Only a rule that every session must know goes into this file, in one line.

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
