// "When" helpers for snooze / reminder pickers: presets and a small typed-input parser.
// Pure functions: the caller passes `now`, results are local-time Dates.

const DAYS = ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'];
const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;

/** `d` moved by whole days, at `h:m` local time (DST-safe). */
function at(d: Date, days: number, h = 8, m = 0): Date {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + days, h, m, 0, 0);
}

export interface Preset { label: string; at: Date }

/** Snooze presets: later today, tomorrow 8:00, next Monday 8:00, in a week. */
export function presets(now: Date): Preset[] {
  const toMon = ((8 - now.getDay()) % 7) || 7;
  return [
    { label: 'Later today', at: new Date(now.getTime() + 3 * HOUR) },
    { label: 'Tomorrow', at: at(now, 1) },
    { label: 'Next week (Mon)', at: at(now, toMon) },
    { label: 'In a week', at: new Date(now.getTime() + 7 * DAY) },
  ];
}

/** Follow-up reminder presets. */
export function remindPresets(now: Date): Preset[] {
  return [
    { label: 'In 1 day', at: new Date(now.getTime() + DAY) },
    { label: 'In 3 days', at: new Date(now.getTime() + 3 * DAY) },
    { label: 'In 1 week', at: new Date(now.getTime() + 7 * DAY) },
  ];
}

function clockOf(h: string | undefined, m: string | undefined, ap: string | undefined): [number, number] | null {
  if (h === undefined) return [8, 0];
  let hh = Number(h);
  const mm = m ? Number(m) : 0;
  if (ap) {
    if (hh < 1 || hh > 12) return null;
    hh = (hh % 12) + (ap === 'pm' ? 12 : 0);
  }
  return hh > 23 || mm > 59 ? null : [hh, mm];
}

/**
 * Parse `3h`, `2d`, `1w`, `fri`, `fri 9`, `fri 9:30pm`, `2026-12-24`, `2026-12-24 09:30`.
 * Weekday and date forms default to 8:00. Returns null for anything unparsable or not after `now`.
 */
export function parseWhen(input: string, now: Date): Date | null {
  const s = input.trim().toLowerCase();
  if (!s) return null;
  let out: Date | null = null;
  let m = /^(\d+)\s*(m|h|d|w)$/.exec(s);
  if (m) {
    const n = Number(m[1]);
    const unit = { m: MIN, h: HOUR, d: DAY, w: 7 * DAY }[m[2] as 'm' | 'h' | 'd' | 'w'];
    out = n > 0 && n <= 3650 ? new Date(now.getTime() + n * unit) : null;
  } else if ((m = /^([a-z]{3})[a-z]*(?:\s+(\d{1,2})(?::(\d{2}))?\s*(am|pm)?)?$/.exec(s))) {
    const dow = DAYS.indexOf(m[1]!);
    const c = clockOf(m[2], m[3], m[4]);
    if (dow >= 0 && c) {
      const ahead = ((dow - now.getDay() + 7) % 7) || 7; // always a future day, a week out when it is today
      out = at(now, ahead, c[0], c[1]);
    }
  } else if ((m = /^(\d{4})-(\d{1,2})-(\d{1,2})(?:[ t]+(\d{1,2})(?::(\d{2}))?)?$/.exec(s))) {
    const c = clockOf(m[4], m[5], undefined);
    const [y, mo, d] = [Number(m[1]), Number(m[2]), Number(m[3])];
    if (c) {
      const t = new Date(y, mo - 1, d, c[0], c[1], 0, 0);
      // Reject rolled-over dates such as 2026-02-31.
      out = t.getFullYear() === y && t.getMonth() === mo - 1 && t.getDate() === d ? t : null;
    }
  }
  return out && out.getTime() > now.getTime() ? out : null;
}

/** "Fri, Dec 4, 8:00 AM" (adds the year when it is not this one). */
export function formatWhen(d: Date, now = new Date()): string {
  const opts: Intl.DateTimeFormatOptions = { weekday: 'short', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' };
  if (d.getFullYear() !== now.getFullYear()) opts.year = 'numeric';
  return d.toLocaleString(undefined, opts);
}

export const unix = (d: Date): number => Math.floor(d.getTime() / 1000);

// ── Send later (compose) ────────────────────────────────────────────────────
export interface SendPreset { id: string; label: string; date: Date }

/** Send-menu entries: in 1 hour, tomorrow 8:00 and next Monday 8:00 (skipped when it is tomorrow). */
export function sendPresets(now: Date): SendPreset[] {
  const tomorrow = at(now, 1);
  const monday = at(now, ((8 - now.getDay()) % 7) || 7);
  const hour: SendPreset = { id: '1h', label: 'in 1 hour', date: new Date(now.getTime() + HOUR) };
  const tom: SendPreset = { id: 'tomorrow', label: 'tomorrow 8:00', date: tomorrow };
  const mon: SendPreset = { id: 'monday', label: 'Monday 8:00', date: monday };
  return monday.getTime() - tomorrow.getTime() >= DAY / 2 ? [hour, tom, mon] : [hour, tom];
}

/** A time ahead, for `time[data-ts]`: "Today 8:00 AM", "Tomorrow …", "Thu 8:00 AM" within a week, else with the date. */
export function formatFuture(d: Date, now: Date): string {
  const hm = d.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
  const days = Math.round((at(d, 0, 0).getTime() - at(now, 0, 0).getTime()) / DAY);
  if (days === 0) return `Today ${hm}`;
  if (days === 1) return `Tomorrow ${hm}`;
  if (days > 1 && days < 7) return `${d.toLocaleDateString(undefined, { weekday: 'short' })} ${hm}`;
  const opts: Intl.DateTimeFormatOptions = d.getFullYear() === now.getFullYear() ? { month: 'short', day: 'numeric' } : { year: 'numeric', month: 'short', day: 'numeric' };
  return `${d.toLocaleDateString(undefined, opts)}, ${hm}`;
}

/** "Fri, Dec 4, 9:00 AM": the parsed time shown next to the custom input. */
export const describe = (d: Date): string => formatWhen(d);
