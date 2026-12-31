# Speed

## Database at scale: indexes, sender counts, contacts, search speed

- v20 WP-A (scale; design `docs/plans/v20-r3.md` D1): migration 023 adds list / count / search indexes (`idx_threads_live`, `idx_threads_unread_date`, `idx_threads_date_live`, `idx_messages_fts_cover`, ...) and two tables kept by triggers on `messages` (insert, BEFORE delete incl. cascade, sender rewrite): `sender_stats` (per sender: n, bulk, name, last_at) and `contacts` (sent / recv / name; "mine" = `app_kv` `stats_me`, view `stats_rcpt` parses To / Cc like `contacts::parse_addr`). `db/stats.rs`: `rebuild` at start (`main.rs`, when `stats_v` or own addresses changed; 1.5 s at 150k messages), `ensure(conn, me)` in readers (rebuilds only if never built or `me` adds an address). Counts include trashed mail; readers subtract trashed threads (`sender_counts::trashed`). Readers switched: `sender_counts`, `categories::resolve_many` / `all_senders`, `contacts::suggest`, `delete_log::wrote_to`, `filters::known_senders`; `threads::container_counts` (+ `container_counts_unread`) one `GROUP BY`; `list_labels` without the names join; `zero::open_count` two indexed counts; search in two phases (ids, then best message + `snippet()` for the page only). Pragmas: 64 MB cache, mmap 256 MB, temp in memory, statement cache 128, `PRAGMA optimize` at open and hourly (`optimize_if_due` in `Db::call`). Bench: `cargo run --release -p email-server --example bench_db` (60k threads: page + sidebar 124 -> 8 ms, text search 104 -> 11 ms, suggest 73-141 -> 1 ms). Tests `tests/scale.rs`, old readers kept as `#[cfg(test)] old_*`. Gaps: name / bulk / last_at in `sender_stats` include trashed and purged mail until the next rebuild (counts are exact); `contacts` names are only "newest wins" per insert order; the sidebar route (`web/routes.rs`) still runs one unread count per container (use `container_counts_unread`).

## Prefetching threads, list cache, offline and errors

- v20 WP-C (client speed and recovery; API `docs/workflow-api.md`, "Client speed and recovery"): `?prefetch=1` + inlined slots (`routes::thread`, `slot_body`; markers `<!--slot:…-->` in `thread_view`), `web/src/{thread-cache,prefetch,list-cache,net,advance-core}.ts` (pure parts tested), `openThread` / `openRow` / `armAdvance` / `settle` in `islands/actions.ts`, list-cache paint + error blocks in `main.ts`, own-echo skip / offline banner / `resync` in `live.ts`, CSS `web/src/v20-c.css` (`content-visibility` on list rows). Compression dropped (Cloudflare compresses). Mock numbers: Enter on a prefetched row = 0 requests before paint, 2 after (AI, read); `e` in the list = POST + sidebar (+ `/notify/info`, `/zero/tick` from other `mail-changed` listeners); 20 `e` in the reader = 21 threads; `g f` cached paint ~22 ms in the cloud box (R1 55 ms). Screens `docs/design/v20/c-*.png`. Gaps: `state.ts` actions (h, M, t put back) still refresh the list at once; sticky toast retries only the failed POSTs, not undo / rules.

## Phone: swipe, tab bar, first list at boot, lazy chunks

- v21 WP-D (phone + load; plan `docs/plans/v21-plan.md` WP-D, design `v21-r3.md` D4, API `docs/workflow-api.md`, "Phone and load"): boot fetch in `public/theme-init.js` (`__bootUrl`, twin `boot-core.ts::startUrl`, parity test) -> `window.__boot` (body text promises), rows pre-painted at `interactive` when the text is there, `main.ts` swaps them in (`#list` keeps an inert `hx-trigger="boot-painted"`: no `hx-trigger` = htmx's default `click`); chunks `assets/c/*` (calendar = `calendar/calendar.ts` loaded by the stub `calendar/view.ts`, grid moved to `grid.ts`; local-ai on idle), `immutable` there, entry `no-cache` + ETag/304 (`routes::static_asset`); the shell no longer puts `?v=` on `app.js` (chunks import `../app.js`; another URL ran a second app). Rows carry no `.row-actions` (invite rows keep theirs), `<template id="row-actions">` + `row-actions.ts::ensureActions` (calls in `motion.ts`), pick-box check = CSS mask. Phone: `touch.ts` + `swipe-core.ts` (right Done, left snooze; 35% / flick), `nav#tabbar` (Screener, Needs answer, Today (was Overview until the merge), Feed, More = `#sidebar.sheet`), `#fab`, CSS `v21-d.css`. Scripts `web/e2e/v21-measure.mjs`, `v21-d-phone.mjs`, `v21-d-hover.mjs`; screens `docs/design/v21/d-*.png`. Numbers (mock, cloud box): app.js 341 -> 263 KB, list 2.9 -> 0.78 KB/row, first row cold 4x in-page ~440-545 ms (no-boot ~570; the boot fetch helps most with network latency), `g o` 4x ~120-230 ms. Gaps: first row under 450 ms only with a real link; `/prefs.json` / `/notify/settings` went before the first paint (deferred in the merge: `after-paint.ts`); `g o` target 180 ms not reliably met.

## Prefetching whole views when idle, Overview cost

- v22 WP-A (browser cost; plan `docs/plans/v22-plan.md`, numbers `docs/plans/v22-r1.md`, "v22 WP-A result"): list cache holds 10 views and Today (`list-cache.ts`, key = full URL with `?tzo=`); `view-prefetch.ts` (+ pure `view-prefetch-core.ts`) fetches `/overview`, `/today?tzo=`, `/containers/feed`, `/containers/needs-answer` (not the shown one) on idle after the first rows, again on `mail-changed` / `list-stale` at most every 10 s while visible; `main.ts` skips the swap when the answer equals the painted copy (no morph); overview quads 12 items / 60 threads read (`overview.rs`), `.quad` `content-visibility: auto` (`v22-a.css`); notify / zero / proposals init after the first paint. Script `web/e2e/v22-measure.mjs` (prints PASS / MISS, never fails). Gaps: no Chrome profile taken, startup modules still evaluated eagerly (no dynamic import), `@cascivo/elements` CSS not trimmed; prefetched copies can be up to the last refresh old (painted, then morphed).

## First load: startup profile; deferring module init until after first paint was measured, no gain

- fix WP-5 (rest of the entry: `look.md`, "Forced colors"): Startup profile (`web/e2e/fix-profile.mjs`, 4x, ~800 ms busy): top self time = `list.ts::rows()` `offsetParent` filter (~230 ms, the first forced layout), app.js module eval (~80), `restore` (~80), `parseHTMLUnsafe` (~25), htmx `processHXOnRoot` (~15). Deferring overview / today / zen / categories / calendar / settings-page init behind `after-paint.ts` was measured (`APPJS=<build> v22-measure.mjs`) and gave nothing (first row 1148 vs 1103 ms, longest task 394 vs 344, noise ~100), so it is not kept. `g z` stays ~525-570 ms at 4x: 15 rows per group (58 KB instead of 99 KB) did not help (`g c`, unchanged, measures the same), so the cost is the fixed view swap, not row count; `ROWS` stays 60.

## Forced layout at startup and on view change removed

- fix WP-6 (perf follow-up to WP-5; numbers = median of 5, 4x CPU, release mock demo, A/B of builds via `APPJS` / `APPCSS` env in `v22-measure.mjs`, `v23-b.mjs`, `v21-a.mjs`, `fix-swap-profile.mjs`): `list.ts::rows()` decides visibility from classes (`rows-core.ts::rowShown`: `.leaving`, collapsed `.stack-items > li` unless `.needs`), no `offsetParent`, so no forced layout at startup (no cache needed: DOM-only). View change (`main.ts::dropRows`, in `htmx:beforeSwap` when `fresh`, not a morph): scroll to 0 while layout is clean, dispose islands, `replaceChildren()` before htmx's swap (htmx's per-node cleanup was ~40% of `g z`); `list.ts::atTop` makes `restore` skip its `scrollTop = 0` (it forced a layout of all new rows). Zen groups get `content-visibility: auto` (`zen.css`). Trace profile of a key chord: `node web/e2e/fix-swap-profile.mjs <base> gz`. Before -> after: first row warm 691 -> 576 ms, longest task (first 3 s) 213 -> 90, `g z` 383-421 -> 147-178, `g c` 313-366 -> 243-257, `g o` 80 -> 48, `g h` 47 -> 46. Gaps: `v22-measure` `g f` is -1 on both builds (script condition); `v21-a` T5 "cursor after 8 deletes" fails on both builds (C8).

## Faster Zen and Categories, smaller app.js, Web Push test

- fix2 speed (after the fix round; numbers = 4x CPU, release mock demo, `fix-swap-profile.mjs` 9 runs, before -> after): `/zen` and `/categories` are list-cache views (`list-cache.ts::cacheable`, first page only) and prefetched on idle after the four v22 views (`view-prefetch-core.ts::targets`), so `g z` / `g c` paint a copy in the key handler; the cached paint empties rows via `main.ts::dropRows` (empty first, then scroll: no forced layout of the copy in `restore`); `zen.ts::enterZen` blurs list focus before the chrome class change (removing a focused list after it forced a layout of every old row); zen 30 rows per group (`web/zen.rs` `ROWS`, was 60); category buttons draw icons with a CSS mask (`categories.css` `--ci`, no inline SVG: 3.7 -> 1.9 KB per row) and rows get `content-visibility`. `categories.ts` keeps cursor and picks (by address) when the answer swaps over the copy, and drops the copy after a set. `g z` median 204 -> 124 ms (to the painted frame 326 -> 207), `g c` 312 -> 122 (456 -> 308); runs vary ~±25 ms between batches. app.js 290 -> 243 KB: palette, compose-extra, reply, signature, attachments, send toast and rule editor are chunks (`islands/mount.ts::lazy`, mounted after the first rows, all preloaded on idle; an `open-palette` before the palette mounts is replayed); the composer stays eager (no form without send checks); `undoLastSend` lives in `islands/undo-live.ts`; the thread Unsubscribe click and `Shift O` import compose-extra on demand (`keys.ts`). First row warm unchanged (632-689 vs 632-653 ms). Scripts: `fix-swap-profile.mjs` prints median and "to painted frame"; `v22-measure.mjs` sends `g` + key as one synthetic chord to a connected target and keeps timed-out samples out of the median (counted as `misses`; `g f` measures ~55 ms); `v22-c.mjs` reads the "Cancelled" toast before it removes itself; `v21-measure.mjs` app.js budget 250 KB. Web Push: `server/tests/push_fake_service.rs` (local fake push service: request shape, VAPID JWT claims + ES256 signature against the served key, 404/410 drop the subscription); manual steps in `docs/deploy.md`. Gaps: `g c` painted frame ~300 ms (paint of 100 rows of 10 mask buttons); a send toast or palette used in the first ~1-3 s after load waits for its chunk (`z` then falls back to the list undo); real FCM / Apple delivery stays manual.

## Faster Categories, send toast before chunks load, push report per device

- fix3 speed (closes the speed items of `docs/pr-v21.md`; numbers = 4x CPU, release mock demo, `fix-swap-profile.mjs` median of 9, base 03ec25c vs this build in the same box): `g c` painted frame 277-343 -> 162-199 ms (rows in the DOM 113-166 -> 63-78). The ten category buttons are one `template#cat-set-tpl` in `category_templates::page` (outside `#cat-body`, so sets / search / tails keep it); `categories.ts::ensureSet` copies them into the cursor or hovered row's empty `span.cat-set` (aria-pressed from `data-cat` / `data-source`, pure `pressedIn`); CSS keeps the group width and hides copies on other rows (phones: cursor row only); the row chip is a CSS hue dot (`.cat-dot`, no inline SVG); first page 30 senders (`category_routes::LIMIT`, was 100; the `li.cat-more` tail loads on scroll). The cost left is one style recalc of ~430 elements (selector matching ~11 ms of it). Send toast: plain DOM, eager in app.js (`islands/undo-toast.ts`, the solid `.tsx` chunk is gone; cleans up on `htmx:beforeCleanupElement` when a second send replaces it), so the countdown and `z` work while chunks are still loading; palette: vite plugin `preloadChunks` adds `<link rel=modulepreload fetchpriority=low>` for the palette chunk and its imports, and an early `open-palette` mounts it at once (`islands/mount.ts`). E2e `web/e2e/fix3-early.mjs` (holds every `/assets/c/*` 8 s: toast + `z` within ~0.6 s of load; Ctrl K ~30 ms; fails on the base build). Web Push: `push::push_report` (per device: service host, HTTP status, error; `push_all` wraps it), `POST /notify/test` returns `enabled` + `devices`, the bell diagnostics show `push test: fcm.googleapis.com 201 ok` (`notify-core.ts::pushTestLine`); manual device checklist in `docs/deploy.md`, "Notifications / Web Push". app.js 249,276 B (budget 250,000: little room left). First row warm 677-800 vs 683 ms (noise). Gaps: real FCM / Apple delivery stays a manual check; `g c` is at the 200 ms line in a slow batch; category buttons on phones need a tap on the row first.

## Page-wide restyles: :has() on the root, cursor :has, hidden list; native feel (Back, title, right click, tooltips)

- native-feel phase 1 (2026-12-26; analysis doc https://claude.ai/artifact/G8fbCMVr2J4xGhSCRctYwL, probes `/mnt/project-files/native-feel/`): the cost of small changes was style recalculation, not JS or network. `.screener-row:has(.thread-row.selected)` restyled ~820 elements per cursor move (26 ms at 4x, 1.4 ms without it): now `.screener-row.cur` set in `list.ts::setCursor`. `#app:has(#rail > #agenda:not(:empty))` and `#app:has(#selbar:not([hidden]))` rechecked the root on every DOM insertion: now `#app.rail-on` (main.ts, `htmx:afterSwap` of `#agenda`) and `#app.picking-on` (`list.ts::paintPicks`). `#app.has-pane #list` uses `content-visibility: hidden` (was `visibility: hidden`, which restyled every row; open = 5 recalcs of ~800 elements -> 3 small ones); `closeReader` scrolls the cursor into view (scrolls are skipped while hidden) and empties the pane one frame later (`#pane[data-closing]`; `openArticle` ignores it). `localizeTimes` writes only changed text / title. Guard: `web/src/css-guard.test.ts` (no `:has(` on html / body / :root / #app / #main or with `.selected`, phone rules exempt). Behaviour: `nav-history.ts` (view change = `pushState` of its hash, open thread = entry `{ pane: id }`, reader moves replace it, in-app close steps back; `popstate` in main.ts), `title.ts` ("(n) Subject · mail", `setTitleCount` from notify.ts; `badgeTitle` moved to `title-core.ts`), right click = `#row-menu` at the pointer with Done / Delete / Move first (`row-menu-core.ts` `ctx`), `tooltip.ts` + pure `tooltip-core.ts` (late chunk; `title` moves to `data-tip` on first hover, 450 ms then warm 0 ms, key parsed from "(g o)"), `native.css` (arrow cursor on chrome, `overscroll-behavior-y: none`, `.tip`), rows select on mouse down (main.ts). Check: `node web/e2e/native-feel.mjs <base> [cpu=4] [runs=3]` (timing PASS / MISS soft, behaviour asserts). Numbers (4x CPU, median of 3, two batches, main vs this): j 64 -> 32 ms, Enter open 187 -> 88-101, j in reader 168-216 -> 120, e 112-120 -> 48-56, c compose 221-233 -> 82-92, Esc compose 104 -> 40-48, g f 238-271 -> 195-219, g o 539-658 -> 336-373, Esc to list 106-117 -> 94-107, Ctrl K 103-114 -> 107-111. app.js 250.6 KB (budget 255). Gaps: Ctrl K (~110 ms: `focus()` forces the palette's layout, the list renders all commands), Esc to list (~100 ms: repaint of the shown list), g o (~350 ms) and new rows (~0.3 ms style per element: 251 KB / 2,269 rules of eager CSS) are left for a CSS consolidation; child `:has(> …)` rules on `#list` / `#pane` stay (cheap); phase 2 (installed app window, badge, mailto, offline shell) and 3 (local data copy) wait for the owner.

## Cleanup round: what CSS costs, date formatters, palette kept mounted, Esc without forced scroll

- native-feel cleanup (2026-12-27; same PR as phase 1): measured before trimming CSS. Chrome selector stats (`disabled-by-default-blink.debug` trace, `/mnt/project-files/native-feel/selstats.mjs`) put all selector matching of `g o` at ~6 ms (1x); 423 custom properties on every element cost nothing measurable (adding 400 more: same); re-inserting 43 rows costs 16 ms at 4x. So deleting or merging CSS files would not speed anything up: not done. Where the time is (4x, inclusive JS profile, `incl.mjs`): `g o` keydown ~190 ms = the list-cache paint inside `htmx:beforeRequest` (htmx swap, `processNode` ~40 ms, the hx-on XPath scan ~15 ms, `parseHTML` ~23 ms, `focus()` / `rehover` forced layouts ~28 ms) for ~1,250 elements (72 quad rows, 16 shown). `content-visibility: auto` on quad rows was tried: style down, layout up (102 vs 64 ms), no gain, not kept. Done: `time.ts` reuses one `Intl.DateTimeFormat` per option set (`toLocale*String(…, opts)` made one per call; ~20 ms per view switch at 4x); `list.ts::setCursor` defers the scroll while the reader hides the list and `closeReader` calls `flushScroll` (no forced layout on Esc when the cursor did not move); the palette stays mounted (`.palette-backdrop[hidden]`; checks for an open palette now use `.palette-backdrop:not([hidden])` in keys, filters, fold, more, settings, sweep, categories, `e2e/v21-a.mjs`) and its rows have `content-visibility: auto` (sizes in `native.css`: items 40px, group titles 18px content). Numbers (4x, median of 5, main+P1 -> this): j in reader 104 -> 64-72 ms, Esc to list 91 -> 79, Ctrl K 107 -> 84-86 (JS 43 -> 22; the rest is style and paint of the list), g o 332 -> 302-326 (noise). Gaps: Overview and view switches are bound by page size and htmx swap work; the next step is fewer elements per row or rendering only visible rows (phase 3).

## Drawing only the rows on screen: rows after the fold wait in a template

- Owner asked 2026-12-27 ("drawing only the rows on screen"). A view switch at 4x CPU was ~90 ms of
  script (htmx swap: parse, `processNode`, forced style in `focus`) plus ~110 ms of style, layout
  and paint for the new rows (Overview: ~1,250 elements, Feed: ~860).
- Server: `templates::list_items_folded` puts the items from `LIST_FOLD` (20) on, and in each
  Overview card from `FOLD` (8) on, inside `<template data-later>`. Template content is parsed but
  gets no style, layout or htmx processing. `aria-selected` stays on the first item only.
- Browser (`web/src/later.ts`): `drawAfterPaint` (from `main.ts` afterSwap of `#list`) draws the
  templates one frame after the view is painted. `initLater` draws them at once on any keydown,
  pointerdown, wheel or scroll, the morph extension draws them in the page and in the answer
  before comparing, and `list.ts::restore` draws them first when the cursor to restore, a pick
  or an open stack is inside one. Drawn rows get `localizeTimes`.
- Measured (Event Timing of the key, median of 5, same build with and without the fold): g f
  176-192 -> 144-168 ms, g o 208-216 -> 184-192 ms. Only ~15 %: the swap itself (script) and the
  cards' chrome stay. `native-feel.mjs` "vis" counts the frame after the drawing, so it shows no
  gain there. The next big step would be keeping a view's nodes when leaving it (no parse,
  `processNode` or new style on return), which changes how `#list` is swapped.
- app.js is 254,682 B (budget 255,000): the next feature must be a lazy chunk.

## Kept views: a list view left stays in the page and comes back as it was

- Built 2026-12-27 after the fold round (coordinator's call: separate PR from #61). Study at 4x
  CPU, Feed: rebuild from HTML ~100 ms, reattach the same nodes ~98 ms (a moved node is styled
  again), id swap of two siblings ~87 ms, a `content-visibility` toggle in place ~44 ms. So the
  element must stay where it is, and no CSS may hang on the ids that move.
- Step 1: every rule on `#list` / `#threads` now selects `:is(.list-view, #list-view-x)` /
  `:is(.threads, #threads-x)` (same weight, never matches the id), `#list` has `class="list-view"`,
  the server's `ul#threads` has `.threads`. Screens were the same before and after (pixel diff).
  `css-guard.test.ts` refuses a new `#list` / `#threads` rule.
- Step 2 (`web/src/view-park.ts`, late chunk; hook `view-park-hook.ts` in `main.ts`): leaving a
  keepable view (`view-park-core.ts::keepable`: containers but the Screener, `view/*`, Overview,
  Today) puts an empty copy of the section (`cloneNode(false)`, `hx-trigger="boot-painted"` so it
  never loads on `load` or `click`) before it and keeps the old one as `.list-view.kept`
  (`content-visibility: hidden; opacity: 0`, same grid cell). A kept view gives up all its ids
  (`data-kept-id`): rows share ids between views, and only the view on screen may hold them.
  Going back (cached-paint path in `main.ts`, only while `lists.get(url)` still has a copy) shows
  the same element, sends synthetic `htmx:afterSwap` / `afterSettle`, and the answer always morphs
  in (`paintedHtml = ''`). At most `KEEP_MAX` (4) kept, oldest dropped. A late answer for a kept
  element goes to `#list` when it is for the view on screen (`views.now`), else nowhere.
- Measured (`web/e2e/kept-views.mjs`, key to next frame, median of 5): back to a seen view g f
  128 -> 64 ms, g o 160 -> 64, g w 80 -> 56, g a 136 -> 72. A first visit is unchanged.
- E2e pitfall: a test that changes view and waits for `#list .thread-row` can catch the old view's
  row, which now stays in the page (hidden) instead of being detached: wait for the new view's
  `ul#threads[data-container=…]`.

## Views built ahead: the first visit to Feed, Waiting, Overview or Today shows at once

- Owner said yes 2026-12-28 (step 1 of the next speed steps). `view-prefetch.ts` already fetched
  Overview, Today, Feed and Needs answer into `lists` when idle; it now also fetches Waiting and
  calls `views.build(url, html)` (`view-park-hook.ts`) for each.
- `view-park.ts::views.build` (only when `view-park-core.ts::toBuild`: keepable, not on screen,
  not kept yet): an empty copy of `#list` goes after it, htmx swaps the HTML in (islands mount,
  `localizeTimes`), `drawLater` draws the template rows, then `hide` moves every id out (in that
  order: template rows carry ids too). It is drawn once under the view on screen (`.warming`,
  `content-visibility: visible`, `opacity: 0`) for two frames, so its style and layout are cached,
  then hidden like any kept view. A first visit then costs what a return costs.
- Measured, first visit at 4x CPU (Event Timing, median of 5): g f 160 -> 64 ms, g o 152 -> 72,
  g h 88 -> 56, g w 48 (it was not fetched ahead before). `native-feel.mjs`: g f 195 -> 122,
  g o 348 -> 153 (now inside its 300 ms budget).
- Cost: the builds run as idle tasks of about 80-130 ms at 4x (20-30 ms at normal speed), about
  1 s after the first list at 4x. A key pressed during one waits for it.

## Lighter Overview: cards draw 5 rows, the rest when a card needs them; no morph for an unchanged view

- Owner said yes 2026-12-28. The Overview was ~1,250 elements (72 rows of ~14 elements, all
  drawn a frame after the first 8 per card). Rows are already lean; the lever is how many are drawn.
- Server: `overview.rs::FOLD` 8 -> 5 (a card shows about 4 rows at 1440 x 900).
- Browser: Overview cards keep their template until the card needs it (`later-cards.ts`, late
  chunk; `later.ts::laterHooks` draws every card until it is loaded): after the first paint only
  cards whose rows do not fill them; a key draws the card with the cursor (`.quad.focus`), a
  pointer down / wheel / scroll the card under it. Tab, `[` and `]` draw nothing (the next key in
  the card does). A morph keeps a card's template when the card on screen has not drawn it (both
  sides hold one), then puts the answer's rows into it (`laterForMorph`). Views built ahead
  (`views.build`) keep the Overview's templates too.
- Kept views remember the HTML they show (`view-park.ts::shows`: the view's last answer when left,
  or the HTML it was built from); `views.take` returns it as `paintedHtml`, so an equal answer is
  not morphed at all. Before, each return morphed the whole view: a ~55 ms task at 4x for the
  Overview after the key's frame.
- Measured at 4x CPU: drawn Overview 1,254 -> 840 elements (726 at first paint); build 176 -> 148 ms;
  a morph with changes 138 -> 108 ms; a return with no change: no task after the frame (was ~55 ms).
- `app.js` is 254,919 B (81 B left): the Overview card logic had to move to the late chunk.

## Ctrl K and Esc: palette rows ready before the first open; why Esc keeps its list layout

- Owner said yes 2026-12-28. Traces at 4x: the first Ctrl K built and styled ~130 palette rows
  (`display: none` until then); later opens reuse them. Esc after `j` in the reader runs
  `flushScroll`, whose `scrollIntoView` lays out the list that was hidden while reading.
- Palette (`islands/palette.tsx`): while idle after mount it sets every row of a usual first open
  (bulk, move and plain commands, unfiltered), so `For` keeps them by command. While closed,
  `.palette-backdrop[hidden]` is `visibility: hidden` instead of `display: none` (`native.css`):
  styled and laid out, unseen, not focusable, out of the accessibility tree. Ctrl K at 4x, key to
  next frame: first open 96 -> 80 ms, later opens 64 -> 56. `native-feel.mjs` shows ~89 because
  it waits one more frame after the palette is open.
- Esc: tried noting the rows in view when the reader opens and skipping the scroll when the
  cursor stays among them. `getBoundingClientRect` on ~95 rows took ~100 ms at 4x (rows below
  the fold force their own layout), so Enter got slower than Esc got faster: reverted. Key to next
  frame Esc is ~48 ms; `native-feel.mjs` "vis" shows ~70 because it adds a frame.
- `view-prefetch.ts` now starts from the late chunk (it waited for the first rows anyway):
  `app.js` 254,919 -> 253,526 B.

## Cold start: the first list from the device copy; where the start time goes

- Owner said yes 2026-12-29 ("faster cold start"). Measured at 4x CPU (`/tmp` probes, mock demo):
  a first-ever visit paints the first row ~170 ms after navigation locally, ~500 ms over a 40 ms
  link (`v21-measure.mjs` cold-first-inpage); a repeat start with the service worker in place
  ~270 ms locally, ~330 ms at 40 ms, ~440 ms at 150 ms.
- Where a repeat start goes (trace): HTML parse ~30 ms, CSS parse ~10, first style ~20, app.js
  evaluate ~15 + DOMContentLoaded handlers ~16, sidebar and agenda swaps ~40, then the list swap
  (parse, htmx, afterSwap ~40) and its layout ~40. The boot list text was there at ~100-145 ms but
  its body is read on the busy main thread, so on a fast link the start is bound by the app's own
  script and style, not the network.
- Done: theme-init.js sends `X-Boot: 1` on its list and sidebar requests; `sw.js` `boot()` answers
  them from `data-v1` when it holds a copy (marked `X-Offline-Copy`), else from the network as any
  data GET. theme-init.js notes `boot.copy.list` / `.sidebar`; `main.ts` paints the copy and then
  `refresh`es that URL (morph). The server's shell usually carries the sidebar already, so its copy
  is rarely used. Signed out: the page load itself goes to /login (the shell is network first),
  so no copy shows. Gain on a 150 ms link: rows ~440 ms instead of after the answer (~510 + paint);
  on a fast link none. Check: `web/e2e/boot-copy.mjs` (rows before the server answer).
- Not done, and why: the shell `/`, `app.js` and `app.css` stay network first (a 304 round trip
  each on a slow link). Serving them from the cache first would save that round trip but can run
  an old `app.js` against a new server whose chunks `precache` already pruned.

## Tooltips stuck on screen or too wide (sidebar)

- 2026-12-31: the quick tip (`tooltip.ts`) hid only on the next `pointerover`, so leaving the window (the
  sidebar sits at its left edge), or leaving during the 450 ms delay, left it on screen. Now it also hides on
  `pointerout` to nowhere, `scroll`, `visibilitychange`, and when its control is gone (`pointermove` check);
  `show` checks `:hover`. Sidebar tips sit beside the row (`place(..., 'right')` in `tooltip-core.ts`)
  instead of covering the next one, and `.tip` is at most 260px wide with `text-wrap: pretty`
  (`native.css`). Checks: `tooltip-core.test.ts`, `web/e2e/native-feel.mjs` (behaviour asserts).
