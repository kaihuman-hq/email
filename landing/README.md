# landing

Static landing page, deployed to Cloudflare Pages (`email-landing`). Output dir: `landing/public`.

## Why plain HTML
The plan calls for `cascivo-web`, but `cargo install --git https://github.com/cascivo/cascivo cascivo-web` was blocked in this session (permission denied by the environment), so it was never installed. This is the fallback: plain static HTML plus a small hand-written stylesheet using cascivo-style tokens (light/dark via `prefers-color-scheme`). To migrate later, port `public/index.html` into a cascivo-web project and swap in `@cascivo/themes`.

Build: none. Preview with `python3 -m http.server -d landing/public`.
