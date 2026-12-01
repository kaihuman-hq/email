# web

Static shell + islands for the htmx UI (pnpm, Vite, Node 22). Backend (axum+maud) serves fragments.

- `pnpm install && pnpm build` -> `dist/` with fixed names: `index.html`, `assets/app.js`, `assets/app.css`.
- `pnpm typecheck` = `tsc --noEmit`. Deps are exact pins; commit `pnpm-lock.yaml`.
- `src/theme.ts` (light/dark on `<html data-theme>`, OS default, per-browser toggle), `src/time.ts` (local dates).
- UI demo with fake mail: `DEMO_TOKEN=demo cargo run -p email-server --example demo` → http://127.0.0.1:8099.
- `src/islands/*`: `keys`, `palette` (Solid), `composer`, `undo-toast` (Solid), mounted via `[data-island]`.
- `functions/[[path]].ts` proxies to `env.BACKEND_URL` (Cloudflare Pages); `public/_routes.json` sends every path
  but static files to it (a path it skips gets `index.html`, which then nests inside the page: `src/guard.ts` refuses that).
- HTML contract with the backend: ids `#sidebar #list #pane #preview #toast-root #palette-root #q`; keep in sync.
- Layout: full-width `#list`; a thread/compose/rules page opens in place in `#pane` (covers the list, `#app.has-pane`);
  `v` toggles `#preview` (`GET /threads/:id?preview=1`, plain text, does not mark read).
- `src/list.ts` keeps cursor, picked rows and open stacks across list swaps; body event `list-stale` re-fetches the list.
- Rows: `.thread-row[data-thrid][data-container]`, stacks `li.stack[data-stack] > .stack-head + ul.stack-items`,
  row buttons `[data-act=label|move|done|waiting|trash|toggle]`, `data-from` = latest sender not me (markup: `server/src/web/templates.rs`).
- Docker: `deploy/Dockerfile` builds web, rust-embed reads `web/dist`.
- Batch POSTs (move, label, read, spam) use `fetch` in `islands/actions.ts` / `islands/bulk.ts`: `htmx.ajax` queues per element and drops the middle of a parallel batch.
- Workflow views: `/view/needs-action`, `/view/label?label=`, `/spam` load into `#list`; `/smart-rules` into `#pane` with the
  `rule-editor` island (live dry run via `POST /smart-rules/dry-run`). API: `docs/workflow-api.md`.
- Refreshes (`list-stale`, sidebar) are morphed (`src/motion.ts`, idiomorph, list items keyed `t-<thrid>` / `s-<stack>`);
  view changes are plain swaps. Rows go through `leave()` (collapse + fade); `rows()` skips `.leaving`.
- `src/filters.ts`: quick-filter chord (`f` + letter), per-view filter memory (sessionStorage) and the address-bar
  hash (`#feed?f=unread`, restored on load); chips are server-rendered (`web/filter_templates.rs`).
- `src/screener.ts` drops decided rows at request start; `src/sent.ts` closes compose after a send (undo restores the draft).
