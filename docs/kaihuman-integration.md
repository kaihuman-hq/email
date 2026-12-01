# kaihuman integration

How the mail client (`mail.kaihuman.com`) works with kaihuman (`app.kaihuman.com`, sign-in at
`auth.kaihuman.com`). Read from the public kaihuman repo: `apps/auth-worker`, `apps/console`.

## Export to a GitHub repository (shipped)

Conversations are committed as Markdown (the `/export` renderer) into a folder of a repository:
one file per conversation (`<subject-slug>-<gm_thrid>.md`, a re-export updates the same file) or
one combined file. Entry points: selection bar (GitHub button), thread toolbar ("To GitHub"),
palette ("Export selected to GitHub…", "Export this conversation to GitHub…").

| Route | Result |
| --- | --- |
| `GET /github/status` | `{connected, login, source: "kaihuman"\|"env", can_sign_in, repo, branch, path, max_files}` |
| `GET /github/repos` | `[{full_name, default_branch}]`, pushable, most recently pushed first (100) |
| `GET /github/branches?repo=` | `["main", …]` (100) |
| `POST /export/github` | form `ids, repo, branch?, path?, format=files\|combined, name?, message?` → `{repo, branch, files: [{path, url, updated}]}` |
| `GET /github/login` | 303 to `github.login_url` + `state`, sets the `gh_oauth_state` cookie (10 minutes) |
| `GET\|POST /github/callback` | takes `state, access_token, refresh_token?, expires_in?`; 303 to `/?github=connected\|failed` |
| `POST /github/logout` | forgets the sign-in token |

Limits: 50 conversations as separate files (the contents API makes one commit per file), 500 as
one combined file. Code: `server/src/github.rs` (client, token), `web/github_routes.rs`,
`web/src/github-export.ts`; tests `server/tests/github.rs` (mock GitHub API).

### Where the token comes from

`github::token()` is the only place that decides; everything else takes a `Client`.

1. **kaihuman sign-in** (`source: "kaihuman"`): the token pair handed to `/github/callback`. Kept
   in server memory only: not in the database, not in a cookie, never sent to the browser. A
   restart or deploy means signing in again. An expiring token (GitHub App, 8 hours) is renewed
   through `github.refresh_url`.
2. **Server token** (`source: "env"`): the env var named by `github.token_env` (default
   `GITHUB_TOKEN`), a Fly secret. Works today with no kaihuman change. Use a fine-grained PAT
   limited to the target repository, *Contents: read and write*:
   `fly secrets set GITHUB_TOKEN=… -a kaihuman-email`.

The sign-in token wins while it is valid. With neither, the dialog says how to connect.

### Can the kaihuman GitHub token be shared? Yes, with one small worker change

Today it cannot be reused as is:

- The auth-worker redirects to `APP_URL/?access_token=…` and the console stores the token in
  browser storage of `app.kaihuman.com`. Storage is per origin: `mail.kaihuman.com` cannot read it.
- The worker has no storage and only one return address (`APP_URL`, or the mobile deep link).

Options considered:

| Option | Verdict |
| --- | --- |
| Cookie on `Domain=kaihuman.com` holding the token | No. Every subdomain (landing pages, share worker, any future app) receives a `repo`-scope token on every request; one weak subdomain leaks it. |
| Mail page reads the console's storage (iframe / `postMessage`) | No. Puts the token in mail-page JavaScript and depends on third-party storage access. |
| **Worker returns the token to a second allow-listed client (`client=mail`)** | Yes. Same GitHub app, same consent, about 20 lines in the worker. The mail server receives the token and keeps it server-side. |
| Own OAuth app for mail | Works, but a second app, secret and consent screen. Fallback if the worker must not change. |

Security of the chosen flow:

- **Login CSRF**: the mail server creates `state`, keeps it in an `HttpOnly; SameSite=Lax;
  Secure` cookie (`Path=/github`) and accepts the callback only when both match. Nobody can
  attach *their* GitHub account to this mailbox (which would send exported mail to their repo).
- The callback also needs the mail session cookie.
- `POST /export/github` and `/github/logout` refuse a foreign `Origin`: `SameSite=Lax` alone does
  not stop sibling `*.kaihuman.com` sites.
- Repository, branch and path are validated (no `..`, no control characters) and URL-encoded.
- **Scope**: the kaihuman app asks for `repo` (all repositories, read and write). The mail server
  then holds that power while signed in. The fine-grained server token is narrower; prefer it if
  one fixed repository is enough.

### Changes needed in kaihuman (not made; the kaihuman repo was not touched)

All in `apps/auth-worker/src/index.ts` plus one var in `wrangler.jsonc`:

1. `wrangler.jsonc` → `"vars"`: add `"MAIL_URL": "https://mail.kaihuman.com"`; add
   `MAIL_URL: string` to `Env`.
2. `login()`: accept `client=mail` with a `state` query parameter (`^[0-9a-f]{32}$`, else 400).
   Build the worker state as `<uuid>:mail:<state>` (same pattern as `:mobile`), so the existing
   cookie equality check covers it.
3. `callback()`: when the state matches `:mail:<state>`, answer with a self-submitting form
   instead of the redirect, so the token never appears in a URL, history or log:

   ```html
   <form method="post" action="${MAIL_URL}/github/callback">
     <input type="hidden" name="state" value="<state>">
     <input type="hidden" name="access_token" value="…">
     <input type="hidden" name="refresh_token" value="…">   <!-- when GitHub sent one -->
     <input type="hidden" name="expires_in" value="…">
   </form><script>document.forms[0].submit()</script>
   ```

   Headers: `Cache-Control: no-store`, `Referrer-Policy: no-referrer`, a CSP that allows only
   this inline script and `form-action ${MAIL_URL}`; clear the state cookie as today.
   (A plain 302 to `${MAIL_URL}/github/callback?state=…&access_token=…` also works with the mail
   side as built, like the console flow, but puts the token in a URL.)
4. Tests in `index.test.ts`: `client=mail` round trip, bad `state` format, state mismatch.
5. `/refresh` needs no change (the mail server calls it server to server; it has no CORS need).

Then on the mail side (config only):

```toml
[github]
login_url = "https://auth.kaihuman.com/login?client=mail"
refresh_url = "https://auth.kaihuman.com/refresh"
```

## Other integration points

- **Promote webhook** (exists: `p`, `POST /threads/{id}/kaihuman`, `server/src/kaihuman.rs`,
  spec §7.5). kaihuman stores everything as files in the user's GitHub repos and the public
  repo has no HTTP ingest endpoint for the configured `webhook_url`. The export
  above can therefore replace the webhook: promote = commit the thread's Markdown into the
  kaihuman repo's inbox folder, `kaihuman_ref` = the file path, badge link = the console URL.
- **Deep links back**: exported Markdown could carry `{base_url}/threads/{gm_thrid}` in its
  front matter so kaihuman can open the conversation.
- **Capture**: kaihuman's share / capture apps could open the mail composer with a prefilled
  draft (needs `to` / `subject` / `body` parameters on `GET /compose`; today it takes `thread`).
- **AI extraction** (`extracted` in the promote payload): write it as front matter (type, due
  date, summary) so kaihuman's due notifications pick it up.
- **Single sign-on for the mail app itself**: possible with the same worker change (GitHub login
  allow-listed to one user) instead of the app token; not needed for a single-user deployment.
