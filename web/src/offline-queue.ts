// Offline (native-feel, owner decision 2026-12-27): own actions and mail written without a
// connection wait in IndexedDB (`mail-offline`) and are sent in order once the network answers.
// Sign-out wipes the database (`Clear-Site-Data` on the logout answer, and `wipeDevice` here).
// Pure rules: `offline-core.ts`. Loaded with the late chunk; `actions.ts` and `sent.ts` import it
// on demand, which the service worker has cached ahead (`sw.js` precache).
import htmx from 'htmx.org';
import { toast } from './toast';
import { backlog } from './net';
import { composeUrl } from './reply-slot-core';
import { outcome, sendLabel, waitText, type Item } from './offline-core';

export type { Item };

const NAME = 'mail-offline';
const STORE = 'queue';
let open: Promise<IDBDatabase> | null = null;

function db(): Promise<IDBDatabase> {
  open ??= new Promise((done, fail) => {
    const r = indexedDB.open(NAME, 1);
    r.onupgradeneeded = () => r.result.createObjectStore(STORE, { keyPath: 'id', autoIncrement: true });
    r.onsuccess = () => {
      // A wipe in another tab (sign-out) closes this one's handle.
      r.result.onversionchange = () => { r.result.close(); open = null; };
      done(r.result);
    };
    r.onerror = () => { open = null; fail(r.error); };
  });
  return open;
}

async function req<T>(mode: IDBTransactionMode, f: (s: IDBObjectStore) => IDBRequest): Promise<T> {
  const d = await db();
  return new Promise((done, fail) => {
    const r = f(d.transaction(STORE, mode).objectStore(STORE));
    r.onsuccess = () => done(r.result as T);
    r.onerror = () => fail(r.error);
  });
}

export const all = (): Promise<Item[]> => req<Item[]>('readonly', (s) => s.getAll());
const put = (i: Item): Promise<unknown> => req('readwrite', (s) => s.put(i));
const del = (id: number): Promise<unknown> => req('readwrite', (s) => s.delete(id));

/** Recount what waits: the sync flag for `actions.ts` and the banner (`#app[data-wait]`). */
async function mark(): Promise<Item[]> {
  const items = await all().catch(() => [] as Item[]);
  backlog.n = items.filter((i) => !i.refused).length;
  const app = document.getElementById('app');
  const text = waitText(items);
  if (app && (app.dataset.wait ?? '') !== text) {
    if (text) app.dataset.wait = text; else delete app.dataset.wait;
  }
  return items;
}

/** Queue a request; it is sent as soon as the network answers. */
export async function enqueue(i: Omit<Item, 'id' | 'at'>): Promise<number> {
  const id = await req<number>('readwrite', (s) => s.add({ ...i, at: Date.now() }));
  await mark();
  later(0);
  return id;
}

/** Take a waiting item back (undo before it was sent); false when it is already gone. */
export async function take(id: number): Promise<boolean> {
  const had = (await all()).some((i) => i.id === id);
  if (had) await del(id);
  await mark();
  return had;
}

let timer: ReturnType<typeof setTimeout> | undefined;
function later(ms: number): void {
  clearTimeout(timer);
  timer = setTimeout(() => void replay(), ms);
}

let running = false;
/** Send what waits, oldest first, one at a time; one tab at a time (Web Locks). */
export async function replay(): Promise<void> {
  if (running || !navigator.onLine) return;
  running = true;
  try {
    if (navigator.locks) await navigator.locks.request('mail-offline-replay', { ifAvailable: true }, (l) => (l ? run() : undefined));
    else await run();
  } finally {
    running = false;
  }
}

async function run(): Promise<void> {
  let sentAny = false;
  for (;;) {
    const next = (await all()).filter((i) => !i.refused).sort((a, b) => a.id! - b.id!)[0];
    if (!next) break;
    let r: Response | undefined;
    try {
      r = await fetch(next.url, {
        method: next.method,
        headers: { 'HX-Request': 'true' },
        ...(next.body ? { body: new URLSearchParams(next.body) } : {}),
      });
    } catch { r = undefined; }
    const o = outcome(r ? r.status : 'network', next.kind);
    if (o === 'wait') { later(15_000); break; }
    if (o === 'signed-out') break; // kept until the owner signs in again
    sentAny = true;
    if (o === 'sent') {
      await del(next.id!);
      if (next.kind === 'send' && r) await sent(next, r);
      continue;
    }
    if (next.kind === 'send') {
      const why = r ? (new DOMParser().parseFromString(await r.text(), 'text/html').body.textContent ?? '').trim() : '';
      await put({ ...next, refused: why || 'refused' });
      refusedToast(next);
    } else {
      await del(next.id!);
      toast('A change made offline was refused by the server.');
    }
  }
  await mark();
  if (sentAny) {
    htmx.trigger(document.body, 'mail-changed');
    htmx.trigger(document.body, 'list-stale');
  }
}

/** A mail written offline reached the server's outbox: its "Sending… Undo" toast, and the form
 * moves to that outbox id (`sent.ts`), so undo still gives the draft back. */
async function sent(i: Item, r: Response): Promise<void> {
  const html = await r.text();
  const id = /data-outbox-id="([^"]+)"/.exec(html)?.[1];
  window.dispatchEvent(new CustomEvent('offline-sent', { detail: { local: i.local, id } }));
  const root = document.getElementById('toast-root');
  if (root) htmx.swap(root, html, { swapStyle: 'innerHTML' } as never, { eventInfo: { target: root, elt: root } } as never);
}

function refusedToast(i: Item): void {
  toast(`Mail ${i.label ?? ''} was not sent: the server refused it`.replace('  ', ' '), () => void reopen(i), { label: 'Open', key: '' });
}

/** Give a refused mail back as a compose form with what was typed. */
async function reopen(i: Item): Promise<void> {
  const v = new URLSearchParams(i.body);
  const thread = v.get('thread') ?? '';
  const mode = v.get('mode') ?? '';
  const url = thread ? composeUrl(thread, mode === 'all' ? 'all' : mode === 'forward' ? 'forward' : 'reply', false) : '/compose';
  await htmx.ajax('get', url, '#pane');
  const form = document.querySelector<HTMLFormElement>('#pane #compose');
  if (!form) return;
  for (const name of ['to', 'cc', 'bcc', 'subject', 'body']) {
    const el = form.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[name=${name}]`);
    const val = v.get(name);
    if (el && val !== null) { el.value = val; el.dispatchEvent(new Event('input', { bubbles: true })); }
  }
  await del(i.id!);
  await mark();
}

/** The compose form's mail, queued (`sent.ts`): a "waits for a connection" note whose undo takes
 * it back and gives the form back (`outbox-cancelled` with the page-local id). */
export async function queueMail(data: FormData): Promise<string> {
  const body = new URLSearchParams();
  data.forEach((v, k) => { if (typeof v === 'string') body.append(k, v); });
  const { local, item } = await queueSend(body);
  const label = sendLabel(body.toString());
  toast(`Mail${label ? ` ${label}` : ''} waits for a connection`, () => {
    void take(item).then((had) => {
      if (had) window.dispatchEvent(new CustomEvent('outbox-cancelled', { detail: { id: local } }));
      else toast('Already handed to the server: use Undo on its Sending note.');
    });
  });
  return local;
}

let localN = 0;
/** Queue the compose form's mail: called by `sent.ts` instead of the request. */
export async function queueSend(body: URLSearchParams): Promise<{ local: string; item: number }> {
  const local = `local-${Date.now()}-${++localN}`;
  const s = body.toString();
  const item = await enqueue({ kind: 'send', method: 'POST', url: '/send', body: s, label: sendLabel(s), local });
  return { local, item };
}

/** Sign-out from this tab: the stored copies and the queue go now, before the answer's
 * `Clear-Site-Data` (kept as the real guarantee). */
export async function wipeDevice(): Promise<void> {
  navigator.serviceWorker?.controller?.postMessage({ type: 'wipe' });
  const d = await open?.catch(() => null);
  d?.close();
  open = null;
  await new Promise<void>((done) => {
    const r = indexedDB.deleteDatabase(NAME);
    r.onsuccess = r.onerror = r.onblocked = () => done();
  });
}

export function initOffline(): void {
  void mark().then((items) => {
    items.filter((i) => i.refused).forEach(refusedToast);
    if (backlog.n) later(0);
  });
  addEventListener('online', () => later(500));
  // The live stream came back: the server answers again.
  addEventListener('live-status', () => { if (backlog.n) later(500); });
  document.addEventListener('submit', (e) => {
    const f = e.target as HTMLFormElement | null;
    const to = f?.getAttribute('action') ?? '';
    if (to === '/logout' || to === '/sessions/revoke-all') void wipeDevice();
  }, true);
  // An opened thread's reply form is stored with it (`sw.js`), so a reply can be written offline.
  document.body.addEventListener('htmx:afterSwap', (e) => {
    const t = (e as CustomEvent<{ target?: Element }>).detail?.target;
    const id = t?.id === 'pane' ? t.querySelector<HTMLElement>(':scope > article[data-thrid]')?.dataset.thrid : undefined;
    if (id && navigator.onLine) navigator.serviceWorker?.controller?.postMessage({ type: 'store-form', path: composeUrl(id, 'reply', true) });
  });
  // Fetch every view's code ahead, so it opens offline.
  const pre = () => navigator.serviceWorker?.controller?.postMessage({ type: 'precache' });
  if (navigator.serviceWorker?.controller) pre();
  navigator.serviceWorker?.addEventListener('controllerchange', pre);
}
