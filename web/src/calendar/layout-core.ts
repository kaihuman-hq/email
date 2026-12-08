// Pure layout for the calendar views: day pieces, overlap columns, all-day lanes, month overflow.
// Positions are wall-clock minutes from `toLocal`, so a 23 h or 25 h DST day keeps its 24 rows.
import { addDays, daysBetween, localDay, periodDays, type WeekStart } from './dates-core.ts';
import type { CalEvent } from './types.ts';

export interface Wall { day: string; minutes: number }
export type ToLocal = (ts: number) => Wall;

/** One day's part of a timed event; `head` / `tail` = the real start / end lies in this piece. */
export interface Piece { id: string; day: string; start: number; end: number; head: boolean; tail: boolean }
export interface Placed extends Piece { col: number; cols: number; span: number }
/** Days covered by a band item, `end` exclusive. */
export interface Span { id: string; start: string; end: string }
export interface Lane { id: string; lane: number; from: number; to: number; contL: boolean; contR: boolean }

export const MIN_MINUTES = 15;
const DAY_MIN = 1440;

/** Wall clock of the browser zone. */
export const browserLocal: ToLocal = (ts) => {
  const d = new Date(ts * 1000);
  return { day: localDay(d), minutes: d.getHours() * 60 + d.getMinutes() };
};

/** UTC seconds of local midnight (browser zone) of a day. */
export function dayStartTs(day: string): number {
  const [y, m, d] = day.split('-').map(Number) as [number, number, number];
  return Math.floor(new Date(y, m - 1, d).getTime() / 1000);
}

export const visible = (ev: CalEvent): boolean => ev.status !== 'cancelled';

/** All-day, and timed events of 24 h or more, go to the all-day band / month bars. */
export function isBand(ev: CalEvent): boolean {
  return ev.all_day || ev.end_ts - ev.start_ts >= 86_400;
}

/** Timed event -> one piece per local day (an end at 00:00 belongs to the day before). */
export function splitByDay(ev: CalEvent, toLocal: ToLocal): Piece[] {
  const s = toLocal(ev.start_ts);
  let e = toLocal(Math.max(ev.end_ts, ev.start_ts));
  if (e.minutes === 0 && e.day > s.day) e = { day: addDays(e.day, -1), minutes: DAY_MIN };
  const out: Piece[] = [];
  for (let day = s.day; day <= e.day; day = addDays(day, 1)) {
    out.push({
      id: ev.id,
      day,
      start: day === s.day ? s.minutes : 0,
      end: day === e.day ? e.minutes : DAY_MIN,
      head: day === s.day,
      tail: day === e.day,
    });
  }
  return out;
}

/** Days of a band item (all-day: the date strings; long timed: local days touched). */
export function bandSpan(ev: CalEvent, toLocal: ToLocal): Span {
  if (ev.all_day && ev.start_date) {
    const end = ev.end_date && ev.end_date > ev.start_date ? ev.end_date : addDays(ev.start_date, 1);
    return { id: ev.id, start: ev.start_date, end };
  }
  const s = toLocal(ev.start_ts);
  const e = toLocal(ev.end_ts);
  const end = e.minutes > 0 ? addDays(e.day, 1) : e.day;
  return { id: ev.id, start: s.day, end: end > s.day ? end : addDays(s.day, 1) };
}

const visEnd = (p: Piece): number => Math.max(p.end, p.start + MIN_MINUTES);

/**
 * Overlap layout of one day: clusters of transitively overlapping pieces, each piece in the first
 * free column, `cols` = columns of its cluster, `span` = free columns to its right it may take.
 */
export function columns(pieces: Piece[]): Placed[] {
  const sorted = [...pieces].sort((a, b) => a.start - b.start || visEnd(b) - visEnd(a) || (a.id < b.id ? -1 : 1));
  const out: Placed[] = [];
  let cluster: Placed[] = [];
  let ends: number[] = [];
  let clusterEnd = -1;
  const close = () => {
    for (const p of cluster) {
      p.cols = ends.length;
      for (let c = p.col + 1; c < ends.length; c++) {
        if (cluster.some((o) => o.col === c && o.start < visEnd(p) && p.start < visEnd(o))) break;
        p.span++;
      }
    }
    out.push(...cluster);
    cluster = [];
    ends = [];
  };
  for (const p of sorted) {
    if (cluster.length && p.start >= clusterEnd) close();
    let col = ends.findIndex((end) => end <= p.start);
    if (col < 0) { col = ends.length; ends.push(0); }
    ends[col] = visEnd(p);
    clusterEnd = cluster.length ? Math.max(clusterEnd, visEnd(p)) : visEnd(p);
    cluster.push({ ...p, col, cols: 1, span: 1 });
  }
  if (cluster.length) close();
  return out;
}

/** Lanes for band items over consecutive `days` (a week row): first free lane, earlier and longer first. */
export function lanes(spans: Span[], days: string[]): Lane[] {
  if (!days.length) return [];
  const first = days[0]!;
  const n = days.length;
  const items = spans
    .map((s) => ({ s, from: daysBetween(first, s.start), to: daysBetween(first, s.end) }))
    .filter((x) => x.to > 0 && x.from < n)
    .sort((a, b) => a.from - b.from || b.to - a.to || (a.s.id < b.s.id ? -1 : 1));
  const ends: number[] = [];
  return items.map(({ s, from, to }) => {
    const f = Math.max(0, from);
    let lane = ends.findIndex((end) => end <= f);
    if (lane < 0) { lane = ends.length; ends.push(0); }
    ends[lane] = Math.min(n, to);
    return { id: s.id, lane, from: f, to: Math.min(n, to), contL: from < 0, contR: to > n };
  });
}

export interface Fit { lanes: number; shown: number[]; more: number[] }

/**
 * Month row overflow for `cap` item slots per cell: `rowLanes` bar lanes in the row, `dayLanes[d]` the
 * lanes occupied on day d, `chips[d]` the timed chips of day d. Visible lanes are the first `lanes`;
 * a day that does not fit shows `shown[d]` chips and a "+more[d]" line in the last slot.
 */
export function monthFit(rowLanes: number, dayLanes: number[][], chips: number[], cap: number): Fit {
  const slotsCap = Math.max(1, cap);
  const over = rowLanes > slotsCap || chips.some((c) => rowLanes + c > slotsCap);
  const L = Math.min(rowLanes, over ? slotsCap - 1 : slotsCap);
  const shown: number[] = [];
  const more: number[] = [];
  chips.forEach((c, d) => {
    const hidden = (dayLanes[d] ?? []).filter((l) => l >= L).length;
    const slots = slotsCap - L;
    if (hidden > 0 || c > slots) {
      const s = Math.max(0, Math.min(c, slots - 1));
      shown.push(s);
      more.push(c - s + hidden);
    } else {
      shown.push(c);
      more.push(0);
    }
  });
  return { lanes: L, shown, more };
}

export const monthCells = (day: string, ws: WeekStart = 1): string[] => periodDays('month', day, ws);
export const weekRange = (day: string, ws: WeekStart = 1, view: 'day' | '3day' | 'week' = 'week'): string[] => periodDays(view, day, ws);

/** Event hue 0-359: the event's own `color`, else a stable hash of its iCal UID. */
export function hue(ev: Pick<CalEvent, 'color' | 'ical_uid' | 'id'>): number {
  const c = Number.parseInt(ev.color, 10);
  if (ev.color !== '' && Number.isFinite(c)) return ((c % 360) + 360) % 360;
  let h = 0;
  for (const ch of ev.ical_uid || ev.id) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return h % 360;
}

export type Look = 'normal' | 'invite' | 'declined' | 'tentative';

/** Unanswered invite = outline, declined = struck, tentative = hatched (r2 D5). */
export function look(ev: CalEvent): Look {
  if (ev.my_status === 'needsAction') return 'invite';
  if (ev.my_status === 'declined') return 'declined';
  if (ev.my_status === 'tentative' || ev.status === 'tentative') return 'tentative';
  return 'normal';
}

export interface Laid { band: Lane[]; spans: Map<string, Span>; timed: Map<string, Placed[]> }

/** Everything a day / week grid needs for `days`. */
export function layDays(events: CalEvent[], days: string[], toLocal: ToLocal): Laid {
  const set = new Set(days);
  const spans = new Map<string, Span>();
  const perDay = new Map<string, Piece[]>(days.map((d) => [d, []]));
  for (const ev of events) {
    if (!visible(ev)) continue;
    if (isBand(ev)) spans.set(ev.id, bandSpan(ev, toLocal));
    else for (const p of splitByDay(ev, toLocal)) if (set.has(p.day)) perDay.get(p.day)!.push(p);
  }
  const timed = new Map<string, Placed[]>();
  for (const [d, ps] of perDay) timed.set(d, columns(ps));
  return { band: lanes([...spans.values()], days), spans, timed };
}
