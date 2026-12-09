import htmx from 'htmx.org';
import { reloadKeeps } from './reply-slot-core';
import { backoff, needsManualReconnect, type LiveState } from './live-core.ts';
import { own } from './net.ts';
import { threads } from './thread-cache.ts';
import { lists } from './list-cache.ts';
import { dropThread } from './prefetch';

interface Ev { type?: string; gm_thrid?: number | string; id?: string; status?: string }

const parse = (e: Event): Ev => {
  try { return JSON.parse((e as MessageEvent).data) as Ev; } catch { return {}; }
};

let state: LiveState = 'connecting';
let lastEventAt: number | undefined;
/** Live connection state for the notification diagnostics. */
export const liveStatus = (): { state: LiveState; lastEventAt?: number } => ({ state, lastEventAt });
// v20: `#app.offline` (banner) while the stream has been down for more than 5 s.
let downTimer: ReturnType<typeof setTimeout> | undefined;
const offline = (s: LiveState): void => {
  const app = document.getElementById('app');
  if (s === 'connected') {
    clearTimeout(downTimer);
    downTimer = undefined;
    app?.classList.remove('offline');
  } else if (!downTimer && !app?.classList.contains('offline')) {
    downTimer = setTimeout(() => { downTimer = undefined; if (state !== 'connected') document.getElementById('app')?.classList.add('offline'); }, 5000);
  }
};
const setState = (s: LiveState): void => {
  state = s;
  offline(s);
  window.dispatchEvent(new CustomEvent('live-status'));
};
const seen = (): void => {
  lastEventAt = Date.now();
  window.dispatchEvent(new CustomEvent('live-status'));
};

/** Reload the open thread; an inline reply under it (fix WP-2) is taken out before the swap
 * (htmx would clean up its handlers) and put into the new `#reply-slot` with its text, focus and
 * caret. A failed load puts it back where it was. */
function reloadOpen(open: string): void {
  const form = document.querySelector<HTMLFormElement>('#pane #compose');
  const thread = form?.querySelector<HTMLInputElement>('input[name=thread]')?.value ?? '';
  const how = reloadKeeps(form ? { inline: form.classList.contains('inline'), thread } : null, open);
  if (how === 'skip') return;
  const slot = form?.parentElement ?? null;
  const active = form?.contains(document.activeElement) ? document.activeElement as HTMLInputElement | HTMLTextAreaElement : null;
  const sel = active && 'selectionStart' in active ? [active.selectionStart, active.selectionEnd] as const : null;
  form?.remove();
  const put = () => {
    if (!form) return;
    const next = document.querySelector<HTMLElement>(`#pane article[data-thrid="${CSS.escape(open)}"] #reply-slot`) ?? slot;
    if (!next) return;
    next.replaceChildren(form);
    // After the swap's own focus handling (the reader focuses `.thread-body`).
    setTimeout(() => {
      if (!active?.isConnected) return;
      active.focus({ preventScroll: true });
      if (sel && sel[0] !== null) active.setSelectionRange(sel[0], sel[1]);
    }, 60);
  };
  // Put back once the new thread is in (the ajax promise can settle before the swap).
  let done = false;
  const once = () => { if (done) return; done = true; document.body.removeEventListener('htmx:afterSettle', settled); put(); };
  const settled = (e: Event) => { if ((e.target as Element | null)?.id === 'pane') once(); };
  if (form) document.body.addEventListener('htmx:afterSettle', settled);
  void htmx.ajax('get', `/threads/${encodeURIComponent(open)}`, '#pane').catch(once);
  if (form) setTimeout(once, 5000);
}

/** Server events → debounced `list-stale` (main re-fetches the list and keeps its state). */
export function initLiveUpdates(): void {
  const updated = new Set<string>();
  let arrived = false; // new mail or a reconnect: never only an own action's echo
  let resync = false; // the server dropped events: the open thread is stale too
  let timer: ReturnType<typeof setTimeout> | undefined;
  let es: EventSource | undefined;
  let attempt = 0;
  let retry: ReturnType<typeof setTimeout> | undefined;
  let wasConnected = false;

  const flush = () => {
    timer = undefined;
    const ids = new Set(updated);
    updated.clear();
    const mine = !arrived && own.all(ids);
    arrived = false;
    const all = resync;
    resync = false;
    ids.forEach(dropThread);
    // The echo of an own action (last 3 s): the page already shows it, so no refetch.
    if (mine) return;
    htmx.trigger(document.body, 'mail-changed');
    htmx.trigger(document.body, 'list-stale');
    const open = document.querySelector<HTMLElement>('#pane article[data-thrid]')?.dataset.thrid;
    if (open && (all || (ids.has(open) && !own.has(open)))) reloadOpen(open);
  };
  const schedule = (e?: Event) => {
    const d = e ? parse(e) : {};
    if (d.gm_thrid !== undefined) updated.add(String(d.gm_thrid));
    if (!e || e.type !== 'thread_updated') arrived = true;
    clearTimeout(timer);
    timer = setTimeout(flush, 300);
  };
  const onOpen = () => {
    attempt = 0;
    // Events sent while we were away are lost: refresh lists and badge once.
    if (wasConnected) schedule();
    wasConnected = true;
    setState('connected');
    seen();
  };

  const connect = () => {
    clearTimeout(retry);
    retry = undefined;
    es?.close();
    const src = new EventSource('/events');
    es = src;
    src.addEventListener('open', onOpen);
    src.addEventListener('hello', seen);
    src.addEventListener('error', () => {
      if (es !== src) return;
      setState('reconnecting');
      // The browser retries by itself unless the response was an HTTP error (e.g. a 502 from the
      // Pages proxy during a deploy): then the source is CLOSED for good and we reconnect.
      if (needsManualReconnect(src.readyState) && !retry) retry = setTimeout(connect, backoff(attempt++));
    });
    src.addEventListener('new_mail', (e) => {
      seen();
      const id = parse(e).gm_thrid;
      if (id !== undefined) window.dispatchEvent(new CustomEvent('mail-arrived', { detail: String(id) }));
      schedule(e);
    });
    // v18: a calendar write in any tab -> the calendar view refetches (`calendar/view.ts`).
    src.addEventListener('cal-changed', () => window.dispatchEvent(new CustomEvent('cal-remote')));
    // fix3: a Gmail draft was imported / dropped; an open composer with that key reacts (islands/drafts.ts).
    src.addEventListener('draft-changed', (e) => {
      seen();
      window.dispatchEvent(new CustomEvent('draft-changed', { detail: parse(e) }));
    });
    src.addEventListener('thread_updated', (e) => { seen(); schedule(e); });
    // WP-B: the server dropped events (lagged): every copy may be stale.
    src.addEventListener('resync', () => { seen(); threads.clear(); lists.clear(); resync = true; schedule(); });
    src.addEventListener('outbox_status', (e) => {
      seen();
      const d = parse(e);
      if (!d.id || !d.status) return;
      window.dispatchEvent(new CustomEvent('outbox-status', { detail: { id: d.id, status: d.status } }));
      if (d.status === 'sent' || d.status === 'sent_unarchived') htmx.trigger(document.body, 'mail-changed');
    });
  };
  const revive = () => {
    if (es && needsManualReconnect(es.readyState)) { attempt = 0; connect(); }
  };
  addEventListener('online', revive);
  document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'visible') revive(); });
  connect();
}
