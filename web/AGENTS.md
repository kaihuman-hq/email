# web

Static shell + islands for the htmx UI (pnpm, Vite, Node 22). Backend (axum+maud) serves fragments.

- `pnpm install && pnpm build` -> `dist/` with fixed names: `index.html`, `assets/app.js`, `assets/app.css`.
- `pnpm typecheck` = `tsc --noEmit`. Deps are exact pins; commit `pnpm-lock.yaml`.
- `src/islands/*`: `keys`, `palette` (Solid), `composer`, `undo-toast` (Solid), mounted via `[data-island]`.
- `functions/[[path]].ts` proxies to `env.BACKEND_URL` (Cloudflare Pages); `public/_routes.json` lists routes.
- HTML contract with the backend: ids `#sidebar #list #pane #toast-root #palette-root #q`; keep in sync.
- Docker: `deploy/Dockerfile` builds web, rust-embed reads `web/dist`.
