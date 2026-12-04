# Sender categories (UX v14-b): plan

Decided without the user (brainstorming done here; no questions asked).

## Categories (10, fixed; key = number key in the view)

| Key | id | Label | Icon | Why |
|---|---|---|---|---|
| 1 | `finance` | Finance | `cat-finance` (card) | banks, brokers, payments, invoices: highest-value mail to find again |
| 2 | `shopping` | Shopping | `cat-shopping` (bag) | orders, shipping, shop marketing |
| 3 | `travel` | Travel | `cat-travel` (plane) | airlines, rail, booking, ride/stay |
| 4 | `dev` | Work & Dev | `cat-dev` (`</>`) | github/npm/crates/CI/cloud/SaaS tools; this user is a developer |
| 5 | `social` | Social | `cat-social` (people) | social networks, community, forums |
| 6 | `news` | Newsletters | `cat-news` (paper) | bulk mail with `List-Unsubscribe` and newsletter platforms |
| 7 | `health` | Health | `cat-health` (heart) | doctors, insurers, pharmacies, fitness |
| 8 | `civic` | Gov & Utilities | `cat-civic` (building) | tax, government, energy, telecom, internet bills |
| 9 | `personal` | Personal | `cat-personal` (person) | people on free-mail domains, family/friends |
| 0 | `other` | Other | `cat-other` (dot) | explicit "doesn't fit": marks a sender as categorized |

Ten fits the number row, is coarse enough to assign in one key press, and covers Gmail's
tabs (Social, Updates, Promotions) plus the usual mailbox-cleanup buckets. "Uncategorized"
is not a category: it is the absence of one (`category:none`).

Icons: new paths in the app's own `templates::icon()` set (same 24px stroke style).

## Storage (migration 015)

`sender_categories(pattern TEXT PRIMARY KEY COLLATE NOCASE, category TEXT NOT NULL, set_at INTEGER NOT NULL)`.
`pattern` = lowercased address or `@domain`. Only manual choices are stored. Local only (not
mirrored to Gmail: categories are a view concept, no label clutter).

## Resolution (pure + one query per page)

`db/categories.rs::resolve_many(conn, addrs)` → per lowercased address `Resolved { category, source }`:
manual address > manual `@domain` (exact domain, then parent domains) > auto > none.
Source is `Manual` ("set by you") or `Auto` ("auto").

Auto (`categories::auto(addr, name, bulk)`, pure, deterministic, tested):
1. Known domain sets per category, suffix-matched (`mail.paypal.com` → `paypal.com`).
2. Local-part / domain-word hints (`invoice`, `billing`, `receipt`, `statement`, `bank` → finance;
   `order`, `shipping`, `shop`, `store` → shopping; `booking`, `flight`, `airline`, `rail` → travel;
   `gov` TLD parts → civic; `ci`, `deploy`, `build` → dev).
3. `bulk` (any message from the sender has `list-unsubscribe` in `headers_json`) → news.
4. Free-mail domain (gmail.com, outlook.com, icloud.com, proton.me, …) and not bulk → personal.
5. Else none. Auto never yields `other`.
Computed on read (list pages, the view, search), never during sync/ingest.

## View `/categories`

- Sidebar "Categories" (Views section), palette "Categories", chord `g c`, hash `#categories`.
- `GET /categories?cat=&q=` : one row per sender address (my identities excluded), message count,
  last mail, display name, domain, current category + source, suggestion. Order: uncategorized and
  then auto-only, then manual; each by count desc. 300 rows max. `cat` = category id, `none`
  (nothing at all), `auto` (auto only, not confirmed), `manual`; empty = all. Category filter
  bar with counts per category (+ icon). `HX-Target: cat-body` returns only the list.
- `POST /categories/set`: repeated `pattern` (address or `@domain`), `category` = id or `clear`
  (drop manual); echo `cat`, `q`. Free-mail domains as `@domain` → 400. Returns the page body.
- Keys (view only): `j`/`k` cursor, `1`-`9`,`0` set the cursor sender (or picked rows),
  Shift + digit sets the whole `@domain`, `a` accepts the auto suggestion, `u` clears (back to
  auto), `x` picks, `/` search, Enter opens `#search?q=from:<addr>`. Buttons do the same.
- Uncategorized-first means the view works like the Screener: assign, the row drops down.

## Rows and filtering

- `RowMeta.category: Option<SenderCategory>` filled with the sender counts (`fill_sender_counts`).
  Row markup: ONE line in `span.meta` before the label chips: icon-only
  `span.chip.chip-cat[data-cat]` with title `Finance · auto|set by you`. No avatar/sender changes.
- Search operator `category:<id>` (and `category:none`), negatable; resolved in Rust to the set of
  matching sender addresses, then `lower(m.from_addr) IN (...)` on any message of the thread.
  The view links each category to `#search?q=category:<id>`. No new list filter chip (keeps the
  filter bar and row CSS untouched for the parallel avatar work).

## Mock mode

`server/examples/demo/extra.rs`: senders in every category (fake `*.example` names on real-looking
service domains only where heuristics need them, e.g. `alerts@paypal.com`), a few manual choices
including a domain rule and an `other`.

## Out of scope / open

On-device AI suggestion (Nano) for uncategorized senders; Gmail label mirroring; per-category
sidebar counts; a list filter chip.
