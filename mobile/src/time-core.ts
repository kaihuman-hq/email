// Pure time formatting (English, 24 h). `now` is unix seconds; `tz` is the local offset as
// Date.getTimezoneOffset() minutes: a number, or a function of the timestamp so each time uses
// the offset that applied then (summer time).
const WEEKDAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September',
  'October', 'November', 'December'];

export type Tz = number | ((ts: number) => number);

const off = (tz: Tz, ts: number) => (typeof tz === 'number' ? tz : tz(ts));
function local(ts: number, tz: Tz): Date { return new Date((ts - off(tz, ts) * 60) * 1000); }
function dayNo(ts: number, tz: Tz): number { return Math.floor((ts - off(tz, ts) * 60) / 86400); }
const pad = (n: number) => String(n).padStart(2, '0');
const wd = (d: Date) => WEEKDAYS[d.getUTCDay()].slice(0, 3);
/** "12 Nov" */
const dm = (d: Date) => `${d.getUTCDate()} ${MONTHS[d.getUTCMonth()].slice(0, 3)}`;
/** "09:41": always two-digit hours, so a time never reads like a duration. */
const hm = (d: Date) => `${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}`;

/** Row time: "now", "12 min", "3 h" (under 6 h), today "14:05", "Yesterday", "Mon", "12 Nov", "12 Nov 2025". */
export function rowTime(at: number, now: number, tz: Tz): string {
  const ago = now - at;
  if (ago < 60) return 'now';
  if (ago < 3600) return `${Math.floor(ago / 60)} min`;
  if (ago < 6 * 3600) return `${Math.floor(ago / 3600)} h`;
  const d = dayNo(now, tz) - dayNo(at, tz);
  const l = local(at, tz);
  if (d <= 0) return hm(l);
  if (d === 1) return 'Yesterday';
  if (d <= 6) return wd(l);
  if (l.getUTCFullYear() === local(now, tz).getUTCFullYear()) return dm(l);
  return `${dm(l)} ${l.getUTCFullYear()}`;
}

export function headline(now: number, tz: Tz): { weekday: string; day: string; month: string } {
  const l = local(now, tz);
  return { weekday: WEEKDAYS[l.getUTCDay()], day: String(l.getUTCDate()), month: MONTHS[l.getUTCMonth()] };
}

export function agendaTime(ev: { start: number; all_day: boolean }, now: number, tz: Tz): string {
  if (ev.all_day) return 'All day';
  const d = dayNo(ev.start, tz) - dayNo(now, tz);
  const l = local(ev.start, tz);
  if (d === 0) return hm(l);
  if (d === 1) return `Tomorrow ${hm(l)}`;
  if (d > 1 && d <= 6) return `${wd(l)} ${hm(l)}`;
  return `${dm(l)} ${hm(l)}`;
}

export function untilLabel(ts: number, now: number, tz: Tz): string {
  const d = dayNo(ts, tz) - dayNo(now, tz);
  const l = local(ts, tz);
  if (d <= 0) {
    const h = l.getUTCHours() % 12 || 12;
    const m = l.getUTCMinutes();
    return `until ${h}${m ? ':' + pad(m) : ''} ${l.getUTCHours() < 12 ? 'am' : 'pm'}`;
  }
  if (d <= 6) return `until ${wd(l)}`;
  return `until ${dm(l)}`;
}

export function foldDate(at: number, now: number, tz: Tz): string {
  const d = dayNo(now, tz) - dayNo(at, tz);
  const l = local(at, tz);
  if (d === 0) return `Today ${hm(l)}`;
  if (d === 1) return `Yesterday ${hm(l)}`;
  if (l.getUTCFullYear() === local(now, tz).getUTCFullYear()) return `${dm(l)}, ${hm(l)}`;
  return `${dm(l)} ${l.getUTCFullYear()}`;
}

export function countLine(open: number, needsYou: number): string {
  if (open <= 0) return 'Nothing open';
  if (needsYou <= 0) return `${open} open`;
  return `${open} open · ${needsYou} ${needsYou === 1 ? 'needs' : 'need'} you`;
}

export function localDay(now: number, tz: Tz): string {
  const l = local(now, tz);
  return `${l.getUTCFullYear()}-${pad(l.getUTCMonth() + 1)}-${pad(l.getUTCDate())}`;
}

/** "Good morning" (5-12), "Good afternoon" (12-17), "Good evening" (17-23), else "Late night". */
export function greeting(now: number, tz: Tz): string {
  const h = local(now, tz).getUTCHours();
  if (h >= 5 && h < 12) return 'Good morning';
  if (h >= 12 && h < 17) return 'Good afternoon';
  if (h >= 17 && h < 23) return 'Good evening';
  return 'Late night';
}

const WORDS = ['Zero', 'One', 'Two', 'Three', 'Four', 'Five', 'Six', 'Seven', 'Eight', 'Nine', 'Ten', 'Eleven', 'Twelve'];
const num = (n: number) => (n >= 0 && n < WORDS.length ? WORDS[n] : String(n));

/** Today's one calm sentence: what needs you, what can wait, what is done. */
export function summaryLine(open: number, needsYou: number, handled: number): string {
  if (open <= 0) return handled > 0 ? `${num(handled)} handled. Nothing open.` : 'Nothing open. The day is yours.';
  const need = Math.min(needsYou, open);
  const rest = open - need;
  const first = need > 0 ? `${num(need)} ${need === 1 ? 'needs' : 'need'} you.` : 'Nothing needs you.';
  const second = rest > 0 ? `${num(rest)} can wait.` : handled > 0 ? `${num(handled)} handled so far.` : 'That is all.';
  return `${first} ${second}`;
}
