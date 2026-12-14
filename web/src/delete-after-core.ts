// "Delete in…": presets, custom input, labels and the undo plan. Pure (no DOM, no network).

export const MIN_DAYS = 1;
export const MAX_DAYS = 3650;
export const PRESETS: { days: number; label: string }[] = [
  { days: 14, label: '2 weeks' }, { days: 30, label: '1 month' }, { days: 182, label: '6 months' }, { days: 365, label: '1 year' },
];

const UNIT: Record<string, number> = { d: 1, w: 7, m: 30, y: 365 };

/** "45" / "10d" / "3w" / "2m" / "1y" (also "3 weeks") -> days, or null outside 1..3650. */
export function parseDays(input: string): number | null {
  const m = /^(\d{1,4})\s*(d|w|m|y)?[a-z]*$/i.exec(input.trim());
  if (!m) return null;
  const n = Number(m[1]) * (UNIT[(m[2] ?? 'd').toLowerCase()] ?? 1);
  return n >= MIN_DAYS && n <= MAX_DAYS ? n : null;
}

/** 14 -> "2 weeks", 30 -> "1 month", 45 -> "45 days". */
export function dayLabel(days: number): string {
  const p = PRESETS.find((x) => x.days === days);
  if (p) return p.label;
  return days === 1 ? '1 day' : `${days} days`;
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
/** "2027-03-14" -> "14 Mar" (empty for a malformed date). */
export function shortDate(iso: string): string {
  const m = /^\d{4}-(\d{2})-(\d{2})$/.exec(iso);
  const mon = m ? MONTHS[Number(m[1]) - 1] : undefined;
  return m && mon ? `${Number(m[2])} ${mon}` : '';
}

export interface Scheduled { threads: number; prev: Record<string, string>; date: string }

/** Undo of a bulk schedule: one cancel per thread, restoring the container it left. */
export function undoPlan(prev: Record<string, string>): { id: string; restore: string }[] {
  return Object.entries(prev).map(([id, restore]) => ({ id, restore }));
}

export const toastText = (n: number, days: number): string =>
  `${n === 1 ? 'Conversation' : `${n} conversations`} will be deleted in ${dayLabel(days)}`;

/** Form body of a schedule (`days`) or a cancel (`restore` optional). */
export function formFor(o: { days?: number; cancel?: boolean; restore?: string; ids?: string[] }): URLSearchParams {
  const b = new URLSearchParams();
  if (o.ids) b.set('ids', o.ids.join(','));
  if (o.cancel) { b.set('cancel', '1'); if (o.restore) b.set('restore', o.restore); } else if (o.days) b.set('days', String(o.days));
  return b;
}
