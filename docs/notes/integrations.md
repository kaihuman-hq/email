# Integrations

## Default sender (Gmail SMTP), Dev view, exports, sender rules view

- UX v4-b: `gmail_smtp` provider is the default sender; Dev view `/dev` + `[dev]` config + smart-rule `move_to_dev`; export routes `/export/*`; plain-words smart rules on-device (`web/src/local-ai/rule.ts`, preview fills the editor, never saves); sender rules view `GET /rules?q&domain&decision&group=domain` + `POST /rules/bulk` (`web/rules_routes.rs`, `rules_templates.rs`, `web/src/rules.ts`; old `routes::rules_view`/`templates::rules_view` are unused).

## Export mail to a GitHub repository, sign-in token

- UX v5-b: export to a GitHub repo (`github.rs`, `web/github_routes.rs`, `web/src/github-export.ts`; `[github]` config). Token = kaihuman sign-in handed to `/github/callback` (process memory only, static in `github.rs`, so no `AppState` field) or `github.token_env`. kaihuman-side worker change still open: `docs/kaihuman-integration.md`. Demo: `DEMO_GITHUB_API=<mock url>`.

## Browser notifications, tab title badge

- UX v6-a: browser notifications (opt-in; bell button `[data-notify]` + palette "Toggle desktop notifications", permission asked on that click, pref in localStorage `notify`). `live.ts` emits `mail-arrived` per `new_mail`; `web/src/notify.ts` batches 1.5 s, asks `GET /notify/info?thrid=` (`web/notify_routes.rs`: only Screener / Needs answer, unread, newest message not mine; also returns `badge` = unread threads there) and alerts only when the tab is hidden/unfocused; >3 collapse to "N new emails"; click opens the thread. Badge = tab title `(n)` + favicon dot, refreshed on `mail-changed`/`list-stale`. Pure logic `notify-core.ts`. Gap: needs an open tab (no Web Push / service worker).

## Live updates that reconnect, notification settings, Web Push

- UX v11-c: notifications fixed + Web Push. Causes: EventSource closed for good on an HTTP error (Pages 502 during a Fly restart) and never reconnected (`live.ts` now reconnects, 1-30 s backoff, `live-core.ts`), no catch-up after reconnect, browser-granted permission without a bell click counted as off (`prefOn`), same-thread tag never re-alerted (`renotify`), filter fixed to Screener/Needs answer (now scope setting "Notify for all new mail"). Bell = popover (`#notify-pop` in `index.html`, `notify.css`): on/off, all-mail scope, push toggle, "Send test notification", diagnostics line (permission · live state · last event · push). Push: payload-less VAPID (ring) -> `web/public/sw.js` fetches `/notify/pending`; page notifications skip when push is on (same focus rule in both). Server: `push.rs`, `db/push.rs`, migration 014, `[push]` config; API `docs/workflow-api.md`, last section. Web logic tests: `node --test web/src/*.test.ts` (in `ci-extra.sh`). Demo: `DEMO_NEW_MAIL_EVERY=<s>`. Playwright needs `channel: 'chromium'` (headless shell denies notifications). Gap: push not verifiable headless (no FCM); iOS needs the app added to the home screen.

## Settings and preferences, send checks, install as an app

- v20 WP-E (settings, send checks, install; plan `docs/plans/v20-plan.md` WP-E, API `docs/workflow-api.md`, "Settings"): prefs in `app_kv['prefs']` (`db/prefs.rs`, `web/settings_routes.rs`: `GET /settings` page, `GET /prefs.json`, `POST /settings`), mirrored to localStorage `pref:<name>` by `web/src/settings.ts` (`initSettings()` runs in `main.ts` before the hash is read); zoom = `html[data-zoom]` (set in `theme-init.js`, no flash), `keys=off` = capture-phase keydown guard in `settings.ts` (Ctrl/⌘ and Esc pass). Send checks `send-core.ts` + `islands/send-check.ts` (htmx:confirm hook), PWA `manifest.webmanifest`. Acceptance script `web/e2e/wp-e.mjs`, screens `docs/design/v20/e-*.png`. Gaps: a browser's first load applies prefs after the fetch (zoom flashes once; later loads are instant); `start` needs a second load in a new browser; theme / preview toggles write back to the server via a click listener.

## Todo in kaihuman from a mail, timeline export

- kaihuman quick links (2026-12-11; design `docs/superpowers/specs/2026-12-11-kaihuman-quick-links-design.md`): the webhook promote is gone (`server/src/kaihuman.rs`, `POST /threads/{id}/kaihuman`, badge). `p` / toolbar `data-act=kaihuman` / palette "Todo in kaihuman" open `{[kaihuman] app_url}/quick-todo#text=..&url=..` in a new tab (`kaihuman-core.ts`, `actions.ts::kaihuman`, `meta[name=kaihuman-app-url]` via `web::stamp_kaihuman`); old `[kaihuman]` keys still parse. Project view "Export timeline (.md)" = `GET /projects/export.md?p=` (`export/timeline.rs`). Other side: kaihuman-hq/kaihuman `/quick-todo` (prefill only, stream picker, fragment kept through sign-in). Gap: `threads.kaihuman_ref` column and `ThreadRow.kaihuman_ref` stay unused.
