// Pure helpers for browser notifications (no DOM; `notify-core.test.mjs` runs them with node).
export interface NotifyInfo { notify: boolean; from: string; subject: string; snippet: string; badge: number }
export interface Note { title: string; body: string; thrid?: string }

/** At most this many separate notifications; a bigger burst collapses into one. */
export const MAX_SEPARATE = 3;

/** Quiet while the user is looking at the tab. */
export const shouldAlert = (visible: boolean, focused: boolean): boolean => !(visible && focused);

export const parsePref = (v: string | null | undefined): boolean => v === 'on';

/** One notification per thread, or a single "N new emails" past `MAX_SEPARATE`. */
export function collapse(items: { thrid: string; info: NotifyInfo }[]): Note[] {
  const list = items.filter((i) => i.info.notify);
  if (list.length === 0) return [];
  if (list.length > MAX_SEPARATE) {
    const names = [...new Set(list.map((i) => i.info.from))];
    const shown = names.slice(0, 3).join(', ');
    return [{ title: `${list.length} new emails`, body: names.length > 3 ? `${shown} and others` : shown }];
  }
  return list.map((i) => ({
    title: i.info.from,
    body: i.info.snippet ? `${i.info.subject}\n${i.info.snippet}` : i.info.subject,
    thrid: i.thrid,
  }));
}

/** `(3) mail`; no prefix at zero. */
export const badgeTitle = (base: string, n: number): string => (n > 0 ? `(${n > 99 ? '99+' : n}) ${base}` : base);
