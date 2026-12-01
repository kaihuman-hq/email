// Browser notifications for new mail in Screener / Needs answer, plus the tab-title and favicon badge.
// Server decides what is worth it (`GET /notify/info`); pure logic lives in `notify-core.ts`.
import { badgeTitle, collapse, parsePref, shouldAlert, type NotifyInfo } from './notify-core';
import { openThread } from './islands/actions';
import { toast } from './toast';

const KEY = 'notify';
const BASE_TITLE = document.title || 'mail';
const supported = typeof Notification !== 'undefined';

const read = (): boolean => {
  try { return parsePref(localStorage.getItem(KEY)); } catch { return false; }
};
const write = (on: boolean): void => {
  try { localStorage.setItem(KEY, on ? 'on' : 'off'); } catch { /* private mode */ }
};

/** Preference on and the browser still allows it. */
export const notificationsOn = (): boolean => supported && read() && Notification.permission === 'granted';

function syncButtons(): void {
  const on = notificationsOn();
  for (const b of document.querySelectorAll<HTMLElement>('[data-notify]')) {
    b.setAttribute('aria-pressed', String(on));
    b.title = !supported ? 'Notifications are not supported here' : on ? 'Desktop notifications on' : 'Turn on desktop notifications';
  }
}

/** Toggle from a user gesture (button / palette): the permission prompt needs one. */
export async function toggleNotifications(): Promise<void> {
  if (!supported) return toast('This browser does not support notifications');
  if (read() && Notification.permission === 'granted') {
    write(false);
    syncButtons();
    return toast('Desktop notifications off');
  }
  if (Notification.permission === 'denied') {
    return toast('Notifications are blocked: allow them in the site settings of your browser');
  }
  const p = Notification.permission === 'granted' ? 'granted' : await Notification.requestPermission();
  write(p === 'granted');
  syncButtons();
  toast(p === 'granted' ? 'Desktop notifications on' : 'Notifications were not allowed');
}

const fetchInfo = async (thrid?: string): Promise<NotifyInfo | null> => {
  try {
    const r = await fetch(`/notify/info${thrid ? `?thrid=${encodeURIComponent(thrid)}` : ''}`, { headers: { accept: 'application/json' } });
    return r.ok ? ((await r.json()) as NotifyInfo) : null;
  } catch { return null; }
};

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

function show(n: { title: string; body: string; thrid?: string }): void {
  try {
    const o = new Notification(n.title, { body: n.body, tag: n.thrid ? `thr-${n.thrid}` : 'burst', icon: '/apple-touch-icon.png' });
    o.onclick = () => {
      window.focus();
      o.close();
      if (n.thrid) openThread(n.thrid);
    };
  } catch { /* some browsers only allow the service worker API */ }
}

async function flush(): Promise<void> {
  burst = undefined;
  const ids = [...pending];
  pending.clear();
  const infos = await Promise.all(ids.map(async (thrid) => ({ thrid, info: await fetchInfo(thrid) })));
  const ok = infos.filter((i): i is { thrid: string; info: NotifyInfo } => i.info !== null);
  const last = ok.at(-1);
  if (last) setBadge(last.info.badge);
  if (!notificationsOn() || !shouldAlert(document.visibilityState === 'visible', document.hasFocus())) return;
  for (const n of collapse(ok)) show(n);
}

export function initNotify(): void {
  syncButtons();
  document.querySelector('[data-notify]')?.addEventListener('click', () => void toggleNotifications());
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
