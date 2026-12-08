import htmx from 'htmx.org';
import { backoff, needsManualReconnect, type LiveState } from './live-core.ts';

interface Ev { type?: string; gm_thrid?: number | string; id?: string; status?: string }

const parse = (e: Event): Ev => {
  try { return JSON.parse((e as MessageEvent).data) as Ev; } catch { return {}; }
};

let state: LiveState = 'connecting';
let lastEventAt: number | undefined;
/** Live connection state for the notification diagnostics. */
export const liveStatus = (): { state: LiveState; lastEventAt?: number } => ({ state, lastEventAt });
const setState = (s: LiveState): void => {
  state = s;
  window.dispatchEvent(new CustomEvent('live-status'));
};
const seen = (): void => {
  lastEventAt = Date.now();
  window.dispatchEvent(new CustomEvent('live-status'));
};

/** Server events → debounced `list-stale` (main re-fetches the list and keeps its state). */
export function initLiveUpdates(): void {
  const updated = new Set<string>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let es: EventSource | undefined;
  let attempt = 0;
  let retry: ReturnType<typeof setTimeout> | undefined;
  let wasConnected = false;

  const flush = () => {
    timer = undefined;
    const ids = new Set(updated);
    updated.clear();
    htmx.trigger(document.body, 'mail-changed');
    htmx.trigger(document.body, 'list-stale');
    const open = document.querySelector<HTMLElement>('#pane article[data-thrid]')?.dataset.thrid;
    if (open && ids.has(open) && !document.querySelector('#pane #compose')) {
      void htmx.ajax('get', `/threads/${encodeURIComponent(open)}`, '#pane');
    }
  };
  const schedule = (e?: Event) => {
    const d = e ? parse(e) : {};
    if (d.gm_thrid !== undefined) updated.add(String(d.gm_thrid));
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
    src.addEventListener('thread_updated', (e) => { seen(); schedule(e); });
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
