// Pure editing logic for the calendar (draft <-> EventInput, patches, undo, scope). No DOM.

import type { Attendee, CalEvent } from './types.ts';

export type { Attendee, CalEvent };

export type When = { local: string; tz: string } | { date: string };

export interface EventInput {
  summary?: string;
  start?: When;
  end?: When;
  location?: string;
  description?: string;
  attendees?: string[];
  rrule?: string[];
  meet?: boolean;
}

export interface Draft {
  summary: string;
  allDay: boolean;
  start: string;
  end: string;
  tz: string;
  location: string;
  description: string;
  attendees: string[];
  rrule: string[];
  meet: boolean;
}

export type Scope = 'this' | 'following' | 'all';
export type Op =
  | { kind: 'create'; event: CalEvent }
  | { kind: 'update'; before: CalEvent; patch: EventInput; scope?: Scope }
  | { kind: 'delete'; event: CalEvent; scope?: Scope };
export type Undo =
  | { kind: 'delete'; id: string }
  | { kind: 'create'; input: EventInput }
  | { kind: 'update'; id: string; patch: EventInput };

const pad = (n: number): string => String(n).padStart(2, '0');

export function wallTime(ts: number, tz: string): string {
  const parts = new Intl.DateTimeFormat('en-CA', {
    timeZone: tz, hourCycle: 'h23', year: 'numeric', month: '2-digit', day: '2-digit',
    hour: '2-digit', minute: '2-digit',
  }).formatToParts(new Date(ts * 1000));
  const g = (t: string): string => parts.find((p) => p.type === t)?.value ?? '00';
  const h = g('hour') === '24' ? '00' : g('hour');
  return `${g('year')}-${g('month')}-${g('day')}T${h}:${g('minute')}`;
}

function shiftDate(date: string, days: number): string {
  const [y, m, d] = date.split('-').map(Number);
  const t = new Date(Date.UTC(y, m - 1, d + days));
  return `${t.getUTCFullYear()}-${pad(t.getUTCMonth() + 1)}-${pad(t.getUTCDate())}`;
}
export const inclusiveEnd = (exclusive: string): string => shiftDate(exclusive, -1);
export const exclusiveEnd = (inclusive: string): string => shiftDate(inclusive, 1);

const nonMe = (ev: CalEvent): string[] => ev.attendees.filter((a) => !a.me).map((a) => a.email);

export function draftFromEvent(ev: CalEvent, displayTz: string): Draft {
  const tz = ev.tz || displayTz;
  return {
    summary: ev.summary,
    allDay: ev.all_day,
    start: ev.all_day ? (ev.start_date ?? '') : wallTime(ev.start_ts, tz),
    end: ev.all_day ? (ev.end_date ?? '') : wallTime(ev.end_ts, tz),
    tz,
    location: ev.location,
    description: ev.description,
    attendees: nonMe(ev),
    rrule: [...ev.rrule],
    meet: false,
  };
}

function when(d: Draft, v: string): When {
  return d.allDay ? { date: v } : { local: v, tz: d.tz };
}

export function toInput(d: Draft): EventInput {
  return {
    summary: d.summary.trim(),
    start: when(d, d.start),
    end: when(d, d.end),
    location: d.location,
    description: d.description,
    attendees: [...d.attendees],
    rrule: [...d.rrule],
    meet: d.meet,
  };
}

const lowerSet = (a: string[]): string => [...new Set(a.map((x) => x.trim().toLowerCase()))].sort().join('\n');
const same = (a: string[], b: string[]): boolean => a.length === b.length && a.every((x, i) => x === b[i]);

export function patchFrom(before: Draft, after: Draft): EventInput {
  const p: EventInput = {};
  if (before.summary.trim() !== after.summary.trim()) p.summary = after.summary.trim();
  if (before.start !== after.start || before.end !== after.end || before.allDay !== after.allDay || before.tz !== after.tz) {
    p.start = when(after, after.start);
    p.end = when(after, after.end);
  }
  if (before.location !== after.location) p.location = after.location;
  if (before.description !== after.description) p.description = after.description;
  if (lowerSet(before.attendees) !== lowerSet(after.attendees)) p.attendees = [...after.attendees];
  if (!same(before.rrule, after.rrule)) p.rrule = [...after.rrule];
  if (before.meet !== after.meet) p.meet = after.meet;
  return p;
}

function validDate(s: string): boolean {
  const m = /^(\d{4})-(\d\d)-(\d\d)/.exec(s);
  if (!m) return false;
  const [y, mo, d] = [Number(m[1]), Number(m[2]), Number(m[3])];
  const t = new Date(Date.UTC(y, mo - 1, d));
  return t.getUTCFullYear() === y && t.getUTCMonth() === mo - 1 && t.getUTCDate() === d;
}

export function validate(d: Draft): string | null {
  const re = d.allDay ? /^\d{4}-\d\d-\d\d$/ : /^\d{4}-\d\d-\d\dT([01]\d|2[0-3]):[0-5]\d$/;
  for (const v of [d.start, d.end]) if (!re.test(v) || !validDate(v)) return 'Invalid date';
  if (d.end <= d.start) return 'End must be after start';
  for (const a of d.attendees) if (!/^[^\s@,<>]+@[^\s@,<>]+\.[^\s@,<>]+$/.test(a)) return `Invalid address: ${a}`;
  return null;
}

export function movePatch(ev: CalEvent, deltaMinutes: number, displayTz: string): EventInput {
  if (ev.all_day) {
    const days = Math.round(deltaMinutes / 1440);
    return {
      start: { date: shiftDate(ev.start_date ?? '', days) },
      end: { date: shiftDate(ev.end_date ?? '', days) },
    };
  }
  const tz = ev.tz || displayTz;
  return {
    start: { local: wallTime(ev.start_ts + deltaMinutes * 60, tz), tz },
    end: { local: wallTime(ev.end_ts + deltaMinutes * 60, tz), tz },
  };
}

export function resizePatch(ev: CalEvent, newEndTs: number, displayTz: string): EventInput {
  if (ev.all_day) return { end: { date: wallTime(newEndTs, 'UTC').slice(0, 10) } };
  const tz = ev.tz || displayTz;
  return { end: { local: wallTime(newEndTs, tz), tz } };
}

const isRecurring = (ev: CalEvent): boolean => ev.recurring_id !== null || ev.rrule.length > 0;

export function inputFromEvent(ev: CalEvent, displayTz: string): EventInput {
  const d = draftFromEvent(ev, displayTz);
  const i: EventInput = {
    summary: ev.summary,
    start: when(d, d.start),
    end: when(d, d.end),
    location: ev.location,
    description: ev.description,
    attendees: d.attendees,
  };
  if (ev.rrule.length > 0 || ev.recurring_id === null) i.rrule = [...ev.rrule];
  return i;
}

export function inverse(op: Op, displayTz: string): Undo | null {
  if (op.kind === 'create') return { kind: 'delete', id: op.event.id };
  if (op.kind === 'delete') {
    if (isRecurring(op.event) && (op.scope === 'following' || op.scope === 'all')) return null;
    return { kind: 'create', input: inputFromEvent(op.event, displayTz) };
  }
  if (op.scope === 'following') return null;
  const full = inputFromEvent(op.before, displayTz);
  const patch: EventInput = {};
  for (const k of Object.keys(op.patch) as (keyof EventInput)[]) {
    if (k === 'start' || k === 'end') {
      patch.start = full.start;
      patch.end = full.end;
    } else if (k === 'meet') {
      patch.meet = false;
    } else if (k in full) {
      (patch as Record<string, unknown>)[k] = full[k];
    }
  }
  return { kind: 'update', id: op.before.id, patch };
}

export function scopeOptions(ev: CalEvent, patch?: EventInput): Scope[] {
  if (!isRecurring(ev)) return [];
  if (patch && patch.rrule !== undefined) return ['following', 'all'];
  return ['this', 'following', 'all'];
}

function guestSets(ev: CalEvent | null, d: Draft): { before: Set<string>; after: Set<string> } {
  const org = ev?.organizer.toLowerCase() ?? '';
  const keep = (a: string): boolean => a !== org;
  const before = new Set((ev ? nonMe(ev) : []).map((a) => a.toLowerCase()).filter(keep));
  const after = new Set(d.attendees.map((a) => a.trim().toLowerCase()).filter(keep));
  return { before, after };
}

export function guestsToNotify(ev: CalEvent | null, d: Draft): number {
  const { before, after } = guestSets(ev, d);
  return new Set([...before, ...after]).size;
}

export function needsNotifyChoice(ev: CalEvent | null, d: Draft): boolean {
  return guestsToNotify(ev, d) > 0;
}

export function whatHappens(d: Draft, opts: { isNew: boolean; before?: CalEvent; notify: boolean }): string {
  const parts = ['Saves to Google Calendar'];
  const { before, after } = guestSets(opts.before ?? null, d);
  const plural = (n: number): string => `${n} guest${n === 1 ? '' : 's'}`;
  if (!opts.notify) {
    if (before.size + after.size > 0) parts.push('guests not notified');
  } else if (opts.isNew) {
    if (after.size > 0) parts.push(`invites ${plural(after.size)}`);
  } else {
    const added = [...after].filter((a) => !before.has(a)).length;
    const removed = [...before].filter((a) => !after.has(a)).length;
    const kept = after.size - added;
    if (added > 0) parts.push(`invites ${plural(added)}`);
    if (kept > 0) parts.push(`updates ${plural(kept)}`);
    if (removed > 0) parts.push(`removes ${plural(removed)}`);
  }
  if (d.rrule.length > 0) parts.push('repeats');
  if (d.meet) parts.push('adds Google Meet');
  return parts.join(' · ');
}

/** UTC seconds of wall time `YYYY-MM-DDTHH:MM` in `tz` (two passes, so DST edges land on the later offset). */
export function zonedTs(wall: string, tz: string): number {
  const asUtc = (w: string): number => {
    const [d, t = '00:00'] = w.split('T');
    const [y, m, dd] = (d ?? '').split('-').map(Number);
    const [h, mi] = t.split(':').map(Number);
    return Date.UTC(y!, m! - 1, dd!, h!, mi!) / 1000;
  };
  const guess = asUtc(wall);
  let ts = guess - (asUtc(wallTime(guess, tz)) - guess);
  ts = guess - (asUtc(wallTime(ts, tz)) - ts);
  return ts;
}
