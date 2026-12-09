// Pure helpers for browser notifications (no DOM).
import { ago, type LiveState } from './live-core.ts';

export interface NotifyInfo { notify: boolean; from: string; subject: string; snippet: string; badge: number }
export interface Note { title: string; body: string; thrid?: string; tag: string; renotify: boolean }
export type Perm = 'granted' | 'denied' | 'default';
export type PushState = 'on' | 'off' | 'unavailable' | 'error';

/** At most this many separate notifications; a bigger burst collapses into one. */
export const MAX_SEPARATE = 3;

/** Quiet only while the user is looking at the tab (visible and its window focused). */
export const shouldAlert = (visible: boolean, focused: boolean): boolean => !(visible && focused);

export const parsePref = (v: string | null | undefined): boolean => v === 'on';

/**
 * Stored preference, else the browser permission: a site already allowed in the browser's
 * settings notifies without a click on the bell; an explicit "off" wins.
 */
export const prefOn = (v: string | null | undefined, perm: Perm): boolean =>
  perm === 'granted' && (v === null || v === undefined ? true : parsePref(v));

export type Bell = 'on' | 'off' | 'blocked' | 'unsupported';
export function bellState(supported: boolean, perm: Perm, v: string | null): Bell {
  if (!supported) return 'unsupported';
  if (perm === 'denied') return 'blocked';
  return prefOn(v, perm) ? 'on' : 'off';
}

const PERM: Record<Perm, string> = { granted: 'granted', denied: 'blocked', default: 'not asked' };

/** One line for the bell popover: why notifications do or do not arrive. */
export function diagnose(d: { permission: Perm | 'unsupported'; live: LiveState; lastEventAt?: number; now: number; push: PushState }): string {
  const p = d.permission === 'unsupported' ? 'Notifications unsupported' : `Permission ${PERM[d.permission]}`;
  return `${p} · live ${d.live} · last event ${ago(d.lastEventAt, d.now)} · push ${d.push}`;
}

/** One notification per thread, or a single "N new emails" past `MAX_SEPARATE`. */
export function collapse(items: { thrid: string; info: NotifyInfo }[]): Note[] {
  const list = items.filter((i) => i.info.notify);
  if (list.length === 0) return [];
  if (list.length > MAX_SEPARATE) {
    const names = [...new Set(list.map((i) => i.info.from))];
    const shown = names.slice(0, 3).join(', ');
    return [{ title: `${list.length} new emails`, body: names.length > 3 ? `${shown} and others` : shown, tag: 'burst', renotify: true }];
  }
  return list.map((i) => ({
    title: i.info.from,
    body: i.info.snippet ? `${i.info.subject}\n${i.info.snippet}` : i.info.subject,
    thrid: i.thrid,
    tag: `thr-${i.thrid}`,
    renotify: true,
  }));
}

/** `(3) mail`; no prefix at zero. */
export const badgeTitle = (base: string, n: number): string => (n > 0 ? `(${n > 99 ? '99+' : n}) ${base}` : base);

/** fix3: answer of `POST /notify/test` (per device: push service host and HTTP status). */
export type PushTest = { enabled?: boolean; errors?: string[]; devices?: { service: string; status?: number | null; ok: boolean; error?: string | null }[] };

/** Bell diagnostics line after "Send test notification". */
export function pushTestLine(r: PushTest | null): string {
  if (!r) return 'push test: no answer';
  if (r.enabled === false) return 'push test: push is off on the server';
  const d = r.devices ?? [];
  if (!d.length) return `push test: ${r.errors?.[0] ?? 'no device subscribed'}`;
  return 'push test: ' + d.map((x) => (x.status ? `${x.service || '?'} ${x.status} ${x.ok ? 'ok' : 'failed'}` : `${x.service || '?'} no answer (${x.error ?? 'unknown'})`)).join(' · ');
}
