// Browser notifications for new mail (Screener / Needs answer, or all mail), the bell popover with
// diagnostics, optional Web Push via `/sw.js`, plus the tab-title and favicon badge.
// Server decides what is worth it (`GET /notify/info`); pure logic lives in `notify-core.ts`.
import { badgeTitle, bellState, collapse, diagnose, prefOn, pushTestLine, shouldAlert, type Note, type PushTest, type NotifyInfo, type Perm, type PushState } from './notify-core.ts';
import { liveStatus } from './live';
import { openThread } from './islands/actions';
import { toast } from './toast';
import { afterFirstList } from './after-paint';

const KEY = 'notify';
const BASE_TITLE = document.title || 'mail';
const supported = typeof Notification !== 'undefined';
const pushSupported = 'serviceWorker' in navigator && typeof PushManager !== 'undefined';

const stored = (): string | null => {
  try { return localStorage.getItem(KEY); } catch { return null; }
};
const write = (on: boolean): void => {
  try { localStorage.setItem(KEY, on ? 'on' : 'off'); } catch { /* private mode */ }
};
const perm = (): Perm => (supported ? Notification.permission : 'denied');

/** Preference on (or never set and the site already allowed) and the browser still allows it. */
export const notificationsOn = (): boolean => supported && prefOn(stored(), perm());

// ---- settings / push ----
interface Settings { scope: 'important' | 'all'; push: { enabled: boolean; public_key: string; subscriptions: number } }
let settings: Settings | null = null;
let pushState: PushState = pushSupported ? 'off' : 'unavailable';
let reg: ServiceWorkerRegistration | undefined;

const json = async <T>(url: string, body?: unknown): Promise<T | null> => {
  try {
    const r = await fetch(url, body === undefined
      ? { headers: { accept: 'application/json' } }
      : { method: 'POST', headers: { 'content-type': 'application/json', accept: 'application/json' }, body: JSON.stringify(body) });
    return r.ok ? ((await r.json().catch(() => ({}))) as T) : null;
  } catch { return null; }
};

const b64url = (s: string): Uint8Array<ArrayBuffer> => {
  const b = atob(s.replace(/-/g, '+').replace(/_/g, '/') + '='.repeat((4 - (s.length % 4)) % 4));
  return Uint8Array.from(b, (c) => c.charCodeAt(0));
};

async function refreshPush(): Promise<void> {
  if (!pushSupported || !reg) { pushState = 'unavailable'; return; }
  if (settings && !settings.push.enabled) { pushState = 'unavailable'; return; }
  try { pushState = (await reg.pushManager.getSubscription()) ? 'on' : pushState === 'error' ? 'error' : 'off'; } catch { pushState = 'error'; }
}

async function setPush(on: boolean): Promise<void> {
  if (!reg || !settings?.push.enabled) return toast('Push is not available here');
  try {
    const cur = await reg.pushManager.getSubscription();
    if (!on) {
      if (cur) { await json('/push/unsubscribe', { endpoint: cur.endpoint }); await cur.unsubscribe(); }
      pushState = 'off';
      return toast('Push off on this device');
    }
    if (perm() !== 'granted' && (await Notification.requestPermission()) !== 'granted') return toast('Notifications were not allowed');
    write(true);
    const sub = cur ?? await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: b64url(settings.push.public_key) });
    if (!(await json('/push/subscribe', sub.toJSON()))) throw new Error('subscribe failed');
    pushState = 'on';
    toast('Push on: notifications arrive with no tab open');
  } catch {
    pushState = 'error';
    toast('Push could not be turned on in this browser');
  } finally {
    sync();
  }
}

// ---- bell + popover ----
const $ = <T extends HTMLElement>(sel: string): T | null => document.querySelector<T>(sel);

function sync(): void {
  const st = bellState(supported, perm(), stored());
  const live = liveStatus();
  for (const b of document.querySelectorAll<HTMLElement>('[data-notify]')) {
    b.setAttribute('aria-pressed', String(st === 'on'));
    b.dataset.state = st;
    b.dataset.live = live.state;
    b.title = st === 'unsupported' ? 'Notifications are not supported here'
      : st === 'blocked' ? 'Notifications are blocked in the browser settings'
      : st === 'on' ? 'Desktop notifications on' : 'Desktop notifications off';
  }
  const s = $('[data-np-state]');
  if (s) { s.textContent = st; s.dataset.v = st; }
  const t = $<HTMLButtonElement>('[data-np-toggle]');
  if (t) { t.textContent = st === 'on' ? 'Turn off' : 'Turn on'; t.disabled = st === 'unsupported'; }
  const all = $<HTMLInputElement>('[data-np-all]');
  if (all) { all.checked = settings?.scope === 'all'; all.disabled = !settings; }
  const push = $<HTMLInputElement>('[data-np-push]');
  if (push) { push.checked = pushState === 'on'; push.disabled = pushState === 'unavailable' || st === 'unsupported' || st === 'blocked'; }
  const d = $('[data-np-diag]');
  if (d) d.textContent = diagnose({ permission: supported ? perm() : 'unsupported', live: live.state, lastEventAt: live.lastEventAt, now: Date.now(), push: pushState }) + (lastTest ? `\n${lastTest}` : '');
}

/** Toggle from a user gesture (button / palette): the permission prompt needs one. */
export async function toggleNotifications(): Promise<void> {
  if (!supported) return toast('This browser does not support notifications');
  if (notificationsOn()) {
    write(false);
    sync();
    return toast('Desktop notifications off');
  }
  if (perm() === 'denied') return toast('Notifications are blocked: allow them in the site settings of your browser');
  const p = perm() === 'granted' ? 'granted' : await Notification.requestPermission();
  write(p === 'granted');
  sync();
  toast(p === 'granted' ? 'Desktop notifications on' : 'Notifications were not allowed');
}

let lastTest = '';

async function sendTest(): Promise<void> {
  if (!notificationsOn()) await toggleNotifications();
  if (!notificationsOn()) return;
  show({ title: 'Test notification', body: 'Notifications work on this device.', tag: 'test', renotify: true });
  const r = await json<PushTest & { pushed?: number }>('/notify/test', {});
  // fix3: the push service's HTTP status per device stays in the bell diagnostics.
  lastTest = pushTestLine(r);
  sync();
  const n = r?.pushed ?? 0;
  toast(r?.errors?.length ? `Test shown; push failed: ${r.errors[0]}` : n ? `Test shown; also pushed to ${n} device${n > 1 ? 's' : ''}` : 'Test shown');
}

const fetchInfo = (thrid?: string): Promise<NotifyInfo | null> =>
  json<NotifyInfo>(`/notify/info${thrid ? `?thrid=${encodeURIComponent(thrid)}` : ''}`);

// ---- badge ----
let iconBase: HTMLImageElement | undefined;
let lastBadge = -1;
function setFavicon(n: number): void {
  const link = document.querySelector<HTMLLinkElement>('link[rel="icon"]');
  if (!link) return;
  link.dataset.orig ??= link.href;
  if (n <= 0) { link.href = link.dataset.orig; link.type = 'image/svg+xml'; return; }
  const draw = (img: HTMLImageElement) => {
    const c = document.createElement('canvas');
    c.width = c.height = 64;
    const g = c.getContext('2d');
    if (!g) return;
    g.drawImage(img, 0, 0, 64, 64);
    g.fillStyle = '#e5484d';
    g.beginPath();
    g.arc(46, 18, 16, 0, Math.PI * 2);
    g.fill();
    link.type = 'image/png';
    link.href = c.toDataURL('image/png');
  };
  if (iconBase?.complete) return draw(iconBase);
  iconBase = new Image();
  iconBase.onload = () => draw(iconBase as HTMLImageElement);
  iconBase.src = link.dataset.orig;
}
export function setBadge(n: number): void {
  if (n === lastBadge) return;
  lastBadge = n;
  document.title = badgeTitle(BASE_TITLE, n);
  setFavicon(n);
}
let badgeTimer: ReturnType<typeof setTimeout> | undefined;
const refreshBadge = (): void => {
  clearTimeout(badgeTimer);
  badgeTimer = setTimeout(() => void fetchInfo().then((i) => i && setBadge(i.badge)), 400);
};

// ---- notifications ----
const pending = new Set<string>();
let burst: ReturnType<typeof setTimeout> | undefined;

function show(n: Note): void {
  const opts: NotificationOptions & { renotify?: boolean } = { body: n.body, tag: n.tag, renotify: n.renotify, icon: '/apple-touch-icon.png', data: { thrid: n.thrid ?? null } };
  // The service worker API also works where `new Notification` throws (Android Chrome).
  if (reg) { void reg.showNotification(n.title, opts).catch(() => undefined); return; }
  try {
    const o = new Notification(n.title, opts);
    o.onclick = () => {
      window.focus();
      o.close();
      if (n.thrid) openThread(n.thrid);
    };
  } catch { /* unsupported */ }
}

async function flush(): Promise<void> {
  burst = undefined;
  const ids = [...pending];
  pending.clear();
  const infos = await Promise.all(ids.map(async (thrid) => ({ thrid, info: await fetchInfo(thrid) })));
  const ok = infos.filter((i): i is { thrid: string; info: NotifyInfo } => i.info !== null);
  const last = ok.at(-1);
  if (last) setBadge(last.info.badge);
  // With push on, the service worker shows them (same focus rule), so not twice.
  if (!notificationsOn() || pushState === 'on' || !shouldAlert(document.visibilityState === 'visible', document.hasFocus())) return;
  for (const n of collapse(ok)) show(n);
}

export function initNotify(): void {
  sync();
  $('[data-np-toggle]')?.addEventListener('click', () => void toggleNotifications());
  $('[data-np-test]')?.addEventListener('click', () => void sendTest());
  $<HTMLInputElement>('[data-np-push]')?.addEventListener('change', (e) => void setPush((e.target as HTMLInputElement).checked));
  $<HTMLInputElement>('[data-np-all]')?.addEventListener('change', (e) => {
    const scope = (e.target as HTMLInputElement).checked ? 'all' : 'important';
    void json('/notify/settings', { scope }).then((r) => {
      if (r && settings) settings.scope = scope;
      toast(r ? (scope === 'all' ? 'Notifying for all new mail' : 'Notifying for Screener and Needs answer') : 'That change could not be saved.');
      sync();
    });
  });
  $('#notify-pop')?.addEventListener('toggle', () => void refreshPush().then(sync));
  addEventListener('live-status', sync);
  setInterval(() => { if ($('#notify-pop')?.matches(':popover-open')) sync(); }, 5000);

  if ('serviceWorker' in navigator) {
    navigator.serviceWorker.register('/sw.js').then((r) => { reg = r; return refreshPush(); }).then(sync).catch(() => undefined);
    navigator.serviceWorker.addEventListener('message', (e) => {
      const d = e.data as { type?: string; thrid?: string };
      if (d?.type === 'open-thread' && d.thrid) openThread(d.thrid);
    });
  }
  afterFirstList(() => void json<Settings>('/notify/settings').then((s) => { settings = s; return refreshPush(); }).then(sync));
  // A push notification clicked while no tab was open: `/?open=<thrid>`.
  const open = new URLSearchParams(location.search).get('open');
  if (open) {
    history.replaceState(history.state, '', location.pathname + location.hash);
    openThread(open);
  }

  window.addEventListener('mail-arrived', (e) => {
    const id = (e as CustomEvent<string>).detail;
    if (!id) return;
    pending.add(id);
    clearTimeout(burst);
    burst = setTimeout(() => void flush(), 1500);
  });
  document.body.addEventListener('mail-changed', refreshBadge);
  document.body.addEventListener('list-stale', refreshBadge);
  refreshBadge();
}
