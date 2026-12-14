// "When" for the Later sheet. Port of web/src/when.ts (parseWhen, formatFuture) with the phone's
// presets: Later today, Tomorrow, Weekend, Next week. Pure: the caller passes `now`; local time.

const DAYS = ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'];
const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;

/** `d` moved by whole days, at `h:m` local time (DST-safe). */
function at(d: Date, days: number, h = 8, m = 0): Date {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + days, h, m, 0, 0);
}

export type PresetId = 'later' | 'tomorrow' | 'weekend' | 'next-week';
export interface Preset { id: PresetId; label: string; at: Date }

/**
 * Later today = 3 h ahead rounded up to the next full hour, offered until 18:00 (later it would be
 * night). Tomorrow 8:00. Weekend = Saturday 9:00, not offered on Saturday or Sunday. Next week = Monday 8:00, not on Sunday
 * (that is Tomorrow).
 */
export function presets(now: Date): Preset[] {
  const out: Preset[] = [];
  if (now.getHours() < 18) {
    const t = new Date(now.getTime() + 3 * HOUR);
    if (t.getMinutes() || t.getSeconds() || t.getMilliseconds()) t.setHours(t.getHours() + 1, 0, 0, 0);
    out.push({ id: 'later', label: 'Later today', at: t });
  }
  out.push({ id: 'tomorrow', label: 'Tomorrow', at: at(now, 1) });
  const dow = now.getDay();
  if (dow >= 1 && dow <= 5) out.push({ id: 'weekend', label: 'Weekend', at: at(now, 6 - dow, 9) });
  // Sunday: Monday 8:00 is tomorrow already, so no separate Next week.
  if (dow !== 0) out.push({ id: 'next-week', label: 'Next week', at: at(now, ((8 - dow) % 7) || 7) });
  return out;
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

/** `3h`, `2d`, `1w`, `fri`, `fri 9`, `fri 9:30pm`, `2026-12-24`, `2026-12-24 09:30`; null when unparsable or not ahead. */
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
    if (dow >= 0 && c) out = at(now, ((dow - now.getDay() + 7) % 7) || 7, c[0], c[1]);
  } else if ((m = /^(\d{4})-(\d{1,2})-(\d{1,2})(?:[ t]+(\d{1,2})(?::(\d{2}))?)?$/.exec(s))) {
    const c = clockOf(m[4], m[5], undefined);
    const [y, mo, d] = [Number(m[1]), Number(m[2]), Number(m[3])];
    if (c) {
      const t = new Date(y, mo - 1, d, c[0], c[1], 0, 0);
      out = t.getFullYear() === y && t.getMonth() === mo - 1 && t.getDate() === d ? t : null;
    }
  }
  return out && out.getTime() > now.getTime() ? out : null;
}

const p2 = (n: number) => String(n).padStart(2, '0');
const hm = (d: Date) => `${p2(d.getHours())}:${p2(d.getMinutes())}`;
const MON = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const WD = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];

/** "Today 16:00", "Tomorrow 08:00", "Sat 09:00" within a week, else "24 Dec, 08:00" (+ year if not this year). */
export function formatFuture(d: Date, now: Date): string {
  const days = Math.round((at(d, 0, 0).getTime() - at(now, 0, 0).getTime()) / DAY);
  if (days === 0) return `Today ${hm(d)}`;
  if (days === 1) return `Tomorrow ${hm(d)}`;
  if (days > 1 && days < 7) return `${WD[d.getDay()]} ${hm(d)}`;
  const year = d.getFullYear() === now.getFullYear() ? '' : ` ${d.getFullYear()}`;
  return `${d.getDate()} ${MON[d.getMonth()]}${year}, ${hm(d)}`;
}

export const unix = (d: Date): number => Math.floor(d.getTime() / 1000);

/** YYYY-MM-DD of the local day (for `POST /zero/tick`). */
export function localDay(d: Date): string {
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

// ── Remind me / Delete in… (WP-M3): presets for the shared Later sheet in its other modes ──────

/** Remind me: Tomorrow, In 3 days, Next week (all 8:00 local). */
export function remindPresets(now: Date): Preset[] {
  return [
    { id: 'tomorrow', label: 'Tomorrow', at: at(now, 1) },
    { id: 'later', label: 'In 3 days', at: at(now, 3) },
    { id: 'next-week', label: 'In a week', at: at(now, 7) },
  ];
}

/** `Delete/YYYY-MM-DD` date `days` from now (UTC day, as the server labels it). */
export function deleteDate(now: Date, days: number): string {
  const d = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate() + days));
  return d.toISOString().slice(0, 10);
}

const WDL = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const MONL = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
const ymd = (s: string) => { const [y, m, d] = s.split('-').map(Number); return new Date(Date.UTC(y!, m! - 1, d!)); };

/** "Wed 24 Dec" (+ year when not this year); `long` = "Wednesday 24 December 2026" (screen readers). */
export function formatDay(day: string, now: Date, long = false): string {
  const d = ymd(day);
  if (Number.isNaN(d.getTime())) return day;
  if (long) return `${WDL[d.getUTCDay()]} ${d.getUTCDate()} ${MONL[d.getUTCMonth()]} ${d.getUTCFullYear()}`;
  const year = d.getUTCFullYear() === now.getFullYear() ? '' : ` ${d.getUTCFullYear()}`;
  return `${WD[d.getUTCDay()]} ${d.getUTCDate()} ${MON[d.getUTCMonth()]}${year}`;
}

export interface DeletePreset { days: number; label: string; date: string }
/** Delete in…: one row per configured day count (`Config.delete_after_days`, default 7 / 30 / 90). */
export function deletePresets(now: Date, days: number[] = [7, 30, 90]): DeletePreset[] {
  return days.filter((n) => Number.isInteger(n) && n > 0 && n <= 3650)
    .map((n) => ({ days: n, label: n === 1 ? 'In 1 day' : `In ${n} days`, date: deleteDate(now, n) }));
}
