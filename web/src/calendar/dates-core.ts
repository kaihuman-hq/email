// Calendar period math on plain day strings (`YYYY-MM-DD`), zone free: every day is handled as a
// UTC date, so no DST or browser zone can shift it. Pure, tested in `dates-core.test.ts`.

export type View = 'day' | '3day' | 'week' | 'month';
export const VIEWS: readonly View[] = ['day', '3day', 'week', 'month'];
/** First day of the week: 1 = Monday, 0 = Sunday, 6 = Saturday. */
export type WeekStart = 0 | 1 | 6;

const DAY = 86_400_000;
const pad = (n: number): string => String(n).padStart(2, '0');

export function isDay(s: string | null | undefined): s is string {
  if (!s || !/^\d{4}-\d\d-\d\d$/.test(s)) return false;
  return toDay(utc(s)) === s;
}

/** Day string -> ms at 00:00 UTC of that date. */
export function utc(day: string): number {
  const [y, m, d] = day.split('-').map(Number) as [number, number, number];
  return Date.UTC(y, m - 1, d);
}

export function toDay(ms: number): string {
  const t = new Date(ms);
  return `${t.getUTCFullYear()}-${pad(t.getUTCMonth() + 1)}-${pad(t.getUTCDate())}`;
}

/** The local calendar day of a `Date` (browser zone). */
export function localDay(d: Date): string {
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

export const addDays = (day: string, n: number): string => toDay(utc(day) + n * DAY);
/** 0 = Sunday .. 6 = Saturday. */
export const weekday = (day: string): number => new Date(utc(day)).getUTCDay();
export const daysBetween = (a: string, b: string): number => Math.round((utc(b) - utc(a)) / DAY);

export function startOfWeek(day: string, ws: WeekStart = 1): string {
  return addDays(day, -((weekday(day) - ws + 7) % 7));
}

export function addMonths(day: string, n: number): string {
  const [y, m, d] = day.split('-').map(Number) as [number, number, number];
  const first = new Date(Date.UTC(y, m - 1 + n, 1));
  const last = new Date(Date.UTC(first.getUTCFullYear(), first.getUTCMonth() + 1, 0)).getUTCDate();
  return toDay(Date.UTC(first.getUTCFullYear(), first.getUTCMonth(), Math.min(d, last)));
}

export const monthStart = (day: string): string => `${day.slice(0, 8)}01`;

/** ISO week number (Monday start) or, for Sunday / Saturday starts, the week that holds 1 January is week 1. */
export function weekNumber(day: string, ws: WeekStart = 1): number {
  if (ws === 1) {
    const thu = addDays(day, 3 - ((weekday(day) + 6) % 7));
    const jan1 = `${thu.slice(0, 4)}-01-01`;
    return Math.floor(daysBetween(jan1, thu) / 7) + 1;
  }
  const start = startOfWeek(day, ws);
  const end = addDays(start, 6);
  const year = end.slice(0, 4);
  const first = startOfWeek(`${year}-01-01`, ws);
  return Math.floor(daysBetween(first, start) / 7) + 1;
}

/** Days shown by a view at `day` (`n` days for day / 3day / week; month = whole weeks covering it). */
export function periodDays(view: View, day: string, ws: WeekStart = 1): string[] {
  if (view === 'month') {
    const first = monthStart(day);
    const start = startOfWeek(first, ws);
    const inMonth = daysBetween(first, addMonths(first, 1));
    const rows = Math.ceil((daysBetween(start, first) + inMonth) / 7);
    return Array.from({ length: rows * 7 }, (_, i) => addDays(start, i));
  }
  const n = view === 'day' ? 1 : view === '3day' ? 3 : 7;
  const start = view === 'week' ? startOfWeek(day, ws) : day;
  return Array.from({ length: n }, (_, i) => addDays(start, i));
}

/** Next (`dir` 1) or previous (-1) period. */
export function step(view: View, day: string, dir: 1 | -1): string {
  if (view === 'month') return addMonths(day, dir);
  return addDays(day, dir * (view === 'day' ? 1 : view === '3day' ? 3 : 7));
}

const fmt = (o: Intl.DateTimeFormatOptions, locale: string) => new Intl.DateTimeFormat(locale, { timeZone: 'UTC', ...o });

/** Toolbar title: "December 2026", "Week 51 · 14–20 Dec", "Tuesday, 8 Dec 2026". */
export function title(view: View, day: string, ws: WeekStart = 1, locale = 'en-GB'): string {
  if (view === 'month') return fmt({ month: 'long', year: 'numeric' }, locale).format(utc(day));
  if (view === 'day') return fmt({ weekday: 'long', day: 'numeric', month: 'short', year: 'numeric' }, locale).format(utc(day));
  const days = periodDays(view, day, ws);
  const a = days[0]!;
  const b = days[days.length - 1]!;
  const dm = fmt({ day: 'numeric', month: 'short' }, locale);
  const d = fmt({ day: 'numeric' }, locale);
  const range = a.slice(0, 7) === b.slice(0, 7)
    ? `${d.format(utc(a))}–${dm.format(utc(b))}`
    : `${dm.format(utc(a))} – ${dm.format(utc(b))}`;
  return view === 'week' ? `Week ${weekNumber(a, ws)} · ${range}` : range;
}

export interface CalState { v: View; d: string }

/** `#calendar?v=week&d=2026-12-15` (the hash names the list view `/calendar`, see `filters.ts`). */
export function toHash(s: CalState): string {
  return `#calendar?v=${s.v}&d=${s.d}`;
}

/** Parse a calendar hash; missing or bad parts are null (the caller picks defaults). */
export function fromHash(hash: string): { v: View | null; d: string | null } | null {
  const m = /^#calendar(?:\?(.*))?$/.exec(hash);
  if (!m) return null;
  const p = new URLSearchParams(m[1] ?? '');
  const v = p.get('v');
  const d = p.get('d');
  return { v: (VIEWS as readonly string[]).includes(v ?? '') ? (v as View) : null, d: isDay(d) ? d : null };
}

/** First day of the week for a locale (`Intl.Locale` week info where the engine has it), else Monday. */
export function weekStartFor(locale: string): WeekStart {
  try {
    const l = new Intl.Locale(locale) as Intl.Locale & { weekInfo?: { firstDay: number }; getWeekInfo?: () => { firstDay: number } };
    const first = (l.getWeekInfo?.() ?? l.weekInfo)?.firstDay;
    if (first === 7) return 0;
    if (first === 6) return 6;
  } catch { /* unknown locale */ }
  return 1;
}
