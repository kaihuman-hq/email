# Offline

## Offline support: what is stored on the device, queue, outbox, wipe on sign-out

- Owner decision 2026-12-27 (native-feel thread, option "Also write mail offline"): the app opens
  without a connection, recent lists and opened threads are kept on the device for reading, own
  actions are queued, mail written offline waits in a device outbox and sends once online, and
  sign-out wipes all of it. This approves storing mail on the device.
- Service worker (`web/public/sw.js`), three caches:
  - `offline-v1`: `offline.html` / `.css` / `.js` (no mail), shown when no shell copy exists; it
    reloads by itself when `/manifest.webmanifest` answers (`location.reload`, not `replace`: the
    same URL with a `#hash` is only a jump inside the page).
  - `app-v1`: the shell `/` and all code. Vite writes `assets/files.json` (plugin `offlineFiles`);
    the page posts `precache` (`offline-queue.ts::initOffline`) and the worker fetches the list,
    the shell and `/compose`. Hashed `/assets/c/*` are cache first, fixed names network first.
  - `data-v1`: htmx GETs of lists, `/sidebar`, `/agenda`, `/threads/{id}` (prefetch and click
    share one key) and compose forms, newest 300. Network first; a copy answers only when there is
    no answer (`X-Offline-Copy: 1`), else a "Not on this device yet" note (lists, threads).
    An opened thread also stores its reply form (`store-form` message), so replies work offline.
  - The first visit is not stored (the worker takes over after it); from the next load on it is.
  - A signed-out answer (redirect to `/login`, 401, opaque redirect) wipes `app-v1` and `data-v1`.
- Queue (`web/src/offline-queue.ts`, IndexedDB `mail-offline`, pure rules `offline-core.ts`):
  `actions.ts::send` (moves, Done, delete, untrash, labels, read) and the read mark queue when
  `navigator.onLine` is false, when older items still wait (`net.ts::backlog`, keeps the order), or
  when retries got no answer. Only `queueable()` URLs are queued: stack moves (`/groups/*`), rules
  and settings need the server's answer and say "Stacks need a connection". Replay: oldest first,
  one tab (Web Locks), on `online`, on SSE reconnect and every 15 s while waiting; 401 keeps the
  items until sign-in; a refused action is dropped with a toast; a refused mail is kept with an
  "Open" toast that refills a compose form.
- Mail offline (`sent.ts`): every `/send` carries a one-time `client_key` (`form.dataset.sendKey`,
  new after a send). Offline, `htmx:configRequest` cancels the request and queues the form data;
  a send with no answer at all (status 0) is queued too. The form closes as after a send; its undo
  takes the item off the queue (`take`) and gives the form back (`outbox-cancelled` with the local
  id). On replay the server's "Sending… Undo" toast shows and the form moves to the real outbox id.
- Server: `db::send_keys` (migration 046): a used key answers with the first send's toast (the undo
  window left), a key still in flight is 409 (the queue waits), a refused send frees its key. Keys
  are kept 30 days. `POST /logout` and `/sessions/revoke-all` send `Clear-Site-Data: "cache",
  "storage"` (caches, IndexedDB, the worker); the page also wipes on those form submits.
- Check: `node web/e2e/offline.mjs <base>` on a fresh mock demo (open offline, read, reply, new
  mail, undo, Done, replay in order, sign-out wipe). native-feel timings unchanged within noise.
- Gaps: files can only be attached online (uploads are not queued); a session that only expires
  keeps the queue (wiped only by sign-out); views never opened online show the note; thread
  buttons that post through `hx-post` (snooze, pin) are not queued.
