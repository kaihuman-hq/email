# kaihuman quick links (mail -> kaihuman) — design

Approved 2026-12-11. Spans two repos: `kaihuman-hq/kaihuman` (console) and `kaihuman-hq/email` (mail app).
One PR per repo, branch `claude/sharp-galileo-x51nzl` in both.

## Why

The mail app's "promote to kaihuman" (`p`, `POST /threads/{id}/kaihuman`) answers 409 because
`[kaihuman] enabled = false`; its target (`webhook_url`) never existed: kaihuman stores everything
as files in the user's GitHub repo and has no ingest endpoint. Use cases:

1. create a new todo from a mail,
2. add a todo to a stream (a `*.todos.md` file),
3. export a project timeline (mail project = Gmail label `Projects/<name>`) to a Markdown file.

## Approaches

- A. Mail server commits to the kaihuman repo via the GitHub API: needs a token on the mail
  server, a second `.todos.md` writer (drift), SHA-conflict retries. Rejected.
- B. **Deep link (chosen)**: the mail app opens the kaihuman console with the todo prefilled;
  kaihuman saves it with its own token, format code and stream list. No new service, no token.
- Timeline export cannot ride a URL (size, browser history): it is a mail-side download.

## Link contract (both repos must match)

```
{app_url}/quick-todo#text=<enc>&url=<enc>&due=YYYY-MM-DD&stream=<enc>
```

- Data in the **fragment** (`#`), never the query: it stays out of server / CDN logs.
- `encodeURIComponent` per value; all optional. `text` = mail subject; `url` = mail thread URL
  (`https://mail.kaihuman.com/threads/<gm_thrid>`, opens the thread on direct navigation);
  `due` only if valid `YYYY-MM-DD`; `stream` = a todo file path (`.kh/x.todos.md`) or stream name
  (file name without `.todos.md`, case-insensitive); unknown / missing = inbox.
- **Never auto-save.** The link only prefills; the user confirms (Enter / Add). Any site can
  craft this link.
- Validate: `url` must be http(s) (else dropped); text trimmed, length-capped (e.g. 500);
  the fragment is cleared from the address bar after it is read.

## kaihuman (console)

- `/quick-todo` reads the fragment (pure parser in `packages/formats` or console `lib`, tested),
  prefills text + due, keeps the link back to the mail on the saved todo (builder's call how:
  e.g. `[subject](url)` in the text if the todo renderer shows links, else text + url), and shows a
  stream picker (all `*.todos.md`), preselected from `stream`, default inbox.
- Use case 2 = same page, stream chosen there.

## email (mail app)

- Replace the webhook promote: `p`, thread toolbar button and palette "Todo in kaihuman" open the
  link in a new tab (`window.open(.., 'noopener')`), built in the browser or server-rendered.
  Config `[kaihuman] app_url` (default `https://app.kaihuman.com`); remove `webhook_url`,
  `api_token_env`, `enabled` handling, `POST /threads/{id}/kaihuman`, the 409 path and their tests
  (keep old config keys parsing-tolerant so existing `config.toml` still loads).
- Project view: "Export timeline (.md)" = `GET` download of the project's messages in date order,
  one line each: date, sender, subject, thread link; header with project name and export date.

## Non-goals

No GitHub writes from the mail server, no auth-worker change, no automatic saves.
