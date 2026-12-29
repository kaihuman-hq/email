// Service worker: Web Push for new mail while no tab is open (UX v11-c).
// Pushes carry no payload; the worker asks the server what to show (`GET /notify/pending`).
// Offline (native-feel, owner decision 2026-12-27: recent mail is kept on the device for reading,
// wiped on sign-out). Three caches:
//   offline-v1  the static offline page (no mail in it), shown when nothing else can be;
//   app-v1      the shell `/` and the app's code (`/assets/files.json` lists it, `precache`);
//   data-v1     lists, sidebar and threads (htmx GETs), the last DATA_MAX of them.
// Online, every request goes to the network first; a copy answers only when there is no answer.
// A signed-out answer (redirect to /login, 401) wipes app-v1 and data-v1; sign-out itself sends
// `Clear-Site-Data`, which wipes everything (caches, IndexedDB, this worker).
const SHELL = 'offline-v1';
const APP = 'app-v1';
const DATA = 'data-v1';
const DATA_MAX = 300;
const OFFLINE = ['/offline.html', '/offline.css', '/offline.js', '/favicon.svg'];
const PUBLIC = ['/theme-init.js', '/manifest.webmanifest', '/favicon.svg', '/apple-touch-icon.png'];

/** Data key of an htmx GET worth keeping, else null: lists, the sidebar, the agenda and threads
 * (a prefetch and a click share one copy). Mirrors `cacheable()` in `list-cache.ts`. */
function dataKey(url) {
  const p = url.pathname;
  if (/^\/threads\/\d+$/.test(p)) return p;
  // Compose forms: new mail, and replies to threads read here (stored with the thread, below).
  if (p === '/compose') return p + url.search;
  if (/^\/(containers\/|view\/|overview|today|home|dev)/.test(p) || /^\/(zen|categories|sidebar|agenda)$/.test(p)) {
    return p + url.search;
  }
  return null;
}

const wipe = () => Promise.all([caches.delete(APP), caches.delete(DATA)]);
const signedOut = (r) => r.type === 'opaqueredirect' || r.status === 401 || (r.redirected && new URL(r.url).pathname === '/login');

self.addEventListener('install', (e) => {
  e.waitUntil(caches.open(SHELL).then((c) => c.addAll(OFFLINE)).catch(() => undefined).then(() => self.skipWaiting()));
});
self.addEventListener('activate', (e) => e.waitUntil((async () => {
  const keep = [SHELL, APP, DATA];
  const keys = await caches.keys();
  await Promise.all(keys.filter((k) => !keep.includes(k)).map((k) => caches.delete(k)));
  if (self.registration.navigationPreload) await self.registration.navigationPreload.enable().catch(() => undefined);
  await self.clients.claim();
})()));

/** Keep the newest DATA_MAX entries (keys come back oldest first; a put moves a key to the end). */
let pruning = false;
async function prune(c) {
  if (pruning) return;
  pruning = true;
  try {
    const keys = await c.keys();
    await Promise.all(keys.slice(0, Math.max(0, keys.length - DATA_MAX)).map((k) => c.delete(k)));
  } finally { pruning = false; }
}

async function putData(key, res) {
  const c = await caches.open(DATA);
  await c.delete(key); // to the end of the order
  await c.put(key, res);
  await prune(c);
}

/** Answer of a data GET with no network: the copy, else a note (threads, lists) or 503. */
async function dataOffline(key) {
  const hit = await caches.match(key, { cacheName: DATA });
  if (hit) {
    const h = new Headers(hit.headers);
    h.set('X-Offline-Copy', '1');
    return new Response(hit.body, { status: 200, headers: h });
  }
  if (key === '/sidebar' || key.startsWith('/agenda')) return new Response('', { status: 503 });
  const note = '<div class="pane-note offline-missing" role="status"><p class="note">Not on this device yet</p>'
    + '<p class="muted">This was not opened while online. It loads as soon as the connection is back.</p></div>';
  return new Response(note, { status: 200, headers: { 'Content-Type': 'text/html; charset=utf-8', 'X-Offline-Copy': 'missing' } });
}

async function data(e, key) {
  try {
    const res = await fetch(e.request);
    if (signedOut(res)) { e.waitUntil(wipe()); return res; }
    if (res.status === 200) e.waitUntil(putData(key, res.clone()).catch(() => undefined));
    return res;
  } catch {
    return dataOffline(key);
  }
}

/** The first list and the sidebar of a page load (`X-Boot`, theme-init.js): the copy on the device
 * at once, so the app opens with its rows like an installed one; the page asks the network right
 * after (`main.ts`, `boot.copy`). No copy yet: the network, as for any data GET. */
async function boot(e, key) {
  const hit = await caches.match(key, { cacheName: DATA });
  if (!hit) return data(e, key);
  const h = new Headers(hit.headers);
  h.set('X-Offline-Copy', '1');
  return new Response(hit.body, { status: 200, headers: h });
}

/** Fetch and store an htmx form (compose) unless a copy is there. */
async function storeForm(path) {
  if (await caches.match(path, { cacheName: DATA })) return;
  const res = await fetch(path, { headers: { 'HX-Request': 'true' }, redirect: 'manual' });
  if (res.status === 200) await putData(path, res);
}

/** Code: hashed chunks never change (cache first); fixed names go to the network first. */
async function code(e, url) {
  const key = url.pathname;
  const c = await caches.open(APP);
  if (key.startsWith('/assets/c/')) {
    const hit = await c.match(key);
    if (hit) return hit;
  }
  try {
    const res = await fetch(e.request);
    if (res.status === 200) e.waitUntil(c.put(key, res.clone()).catch(() => undefined));
    return res;
  } catch {
    return (await c.match(key)) ?? Response.error();
  }
}

/** Page loads: the network (preload first); the shell copy offline, else the offline page. */
async function page(e, url) {
  const shell = url.pathname === '/';
  let res = await e.preloadResponse.catch(() => undefined);
  try {
    // A failed preload is retried over fetch: the network may be back already.
    res ??= await fetch(e.request);
  } catch {
    res = undefined;
  }
  if (res) {
    if (signedOut(res)) e.waitUntil(wipe());
    else if (shell && res.status === 200) e.waitUntil(caches.open(APP).then((c) => c.put('/', res.clone())).catch(() => undefined));
    return res;
  }
  if (shell) {
    const hit = await caches.match('/', { cacheName: APP });
    if (hit) return hit;
  }
  return (await caches.match('/offline.html', { cacheName: SHELL })) ?? Response.error();
}

self.addEventListener('fetch', (e) => {
  const req = e.request;
  const url = new URL(req.url);
  if (req.method !== 'GET' || url.origin !== location.origin) return;
  if (OFFLINE.includes(url.pathname) && !PUBLIC.includes(url.pathname)) {
    e.respondWith(fetch(req).catch(async () => (await caches.match(url.pathname, { cacheName: SHELL })) ?? Response.error()));
    return;
  }
  if (req.mode === 'navigate') return void e.respondWith(page(e, url));
  if (url.pathname.startsWith('/assets/') || PUBLIC.includes(url.pathname)) return void e.respondWith(code(e, url));
  const key = req.headers.get('HX-Request') ? dataKey(url) : null;
  if (key) e.respondWith(req.headers.get('X-Boot') ? boot(e, key) : data(e, key));
});

/** Fetch the app's code ahead (lazy chunks too), so every view opens offline; drop old chunks. */
async function precache() {
  const r = await fetch('/assets/files.json', { cache: 'no-store' });
  if (!r.ok) return;
  const files = [...(await r.json()), ...PUBLIC];
  const c = await caches.open(APP);
  const have = new Set((await c.keys()).map((k) => new URL(k.url).pathname));
  // The shell too: the first visit loaded before this worker was in charge.
  const shell = await fetch('/', { cache: 'no-store', redirect: 'manual' }).catch(() => null);
  if (shell && signedOut(shell)) return void (await wipe());
  if (shell?.status === 200) await c.put('/', shell);
  await storeForm('/compose').catch(() => undefined);
  for (const f of files) {
    if (f.startsWith('/assets/c/') && have.has(f)) continue;
    try {
      const res = await fetch(f, { cache: 'no-cache' });
      if (res.ok) await c.put(f, res);
    } catch { return; } // offline again: the next load tries
  }
  const want = new Set([...files, '/']);
  await Promise.all([...have].filter((p) => !want.has(p)).map((p) => c.delete(p)));
}

self.addEventListener('message', (e) => {
  const t = e.data?.type;
  if (t === 'precache') e.waitUntil(precache().catch(() => undefined));
  else if (t === 'wipe') e.waitUntil(wipe());
  // A thread was opened: store its reply form, so a reply can be written offline.
  else if (t === 'store-form' && /^\/compose\?thread=\d+&inline=1$/.test(e.data.path ?? '')) e.waitUntil(storeForm(e.data.path).catch(() => undefined));
});

const focusedClient = async () => {
  const list = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });
  return list.find((c) => c.visibilityState === 'visible' && c.focused);
};

self.addEventListener('push', (e) => {
  e.waitUntil((async () => {
    if (await focusedClient()) return; // the user is looking at the app
    let notes = [];
    try {
      const since = Math.floor(Date.now() / 1000) - 120;
      const r = await fetch(`/notify/pending?since=${since}`, { credentials: 'same-origin', headers: { accept: 'application/json' } });
      if (r.ok) notes = await r.json();
    } catch { /* offline: generic note below */ }
    if (!Array.isArray(notes) || notes.length === 0) {
      return self.registration.showNotification('New mail', { tag: 'push', icon: '/apple-touch-icon.png' });
    }
    await Promise.all(notes.slice(0, 3).map((n) => self.registration.showNotification(n.title, {
      body: n.body,
      tag: n.thrid ? `thr-${n.thrid}` : `note-${n.id}`,
      renotify: true,
      icon: '/apple-touch-icon.png',
      data: { thrid: n.thrid ? String(n.thrid) : null, ...(n.url ? { url: n.url } : {}) },
    })));
  })());
});

self.addEventListener('notificationclick', (e) => {
  e.notification.close();
  const thrid = e.notification.data?.thrid;
  const url = e.notification.data?.url;
  e.waitUntil((async () => {
    const list = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });
    const c = list[0];
    if (c) {
      await c.focus();
      if (url && !thrid) { try { await c.navigate(new URL(url, c.url).href); } catch { /* keep the window */ } return; }
      if (thrid) c.postMessage({ type: 'open-thread', thrid });
      return;
    }
    await self.clients.openWindow(thrid ? `/?open=${encodeURIComponent(thrid)}` : `/${url || ''}`);
  })());
});
