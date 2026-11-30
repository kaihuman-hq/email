# landing

Static landing page built with [cascivo-web](https://github.com/cascivo/cascivo) and deployed to Cloudflare Pages (`email-landing`).

- Content: `pages/` (Markdown with `cv` fences), layout: `layouts/`, static files: `public/`, config: `site.toml` (theme `light`, `dark_theme = "dark"`).
- Install: `cargo install --git https://github.com/cascivo/cascivo cascivo-web --locked`
- Build: `cascivo-web build landing --out landing/dist` (from repo root)
- Output dir: `landing/dist`
- Preview: `cascivo-web dev landing`
- Deploy: `wrangler pages deploy landing/dist --project-name email-landing` (CI does this on push to `main`).
