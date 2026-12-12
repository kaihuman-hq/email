// Pure time formatting (English, 24 h). `now` is unix seconds; `tzo` is Date.getTimezoneOffset() minutes.
const WEEKDAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September',
  'October', 'November', 'December'];

function local(ts: number, tzo: number): Date { return new Date((ts - tzo * 60) * 1000); }
function dayNo(ts: number, tzo: number): number { return Math.floor((ts - tzo * 60) / 86400); }
const pad = (n: number) => String(n).padStart(2, '0');
const wd = (d: Date) => WEEKDAYS[d.getUTCDay()].slice(0, 3);
const md = (d: Date) => `${MONTHS[d.getUTCMonth()].slice(0, 3)} ${d.getUTCDate()}`;
const hm = (d: Date) => `${d.getUTCHours()}:${pad(d.getUTCMinutes())}`;

export function rowTime(at: number, now: number, tzo: number): string {
  const d = dayNo(now, tzo) - dayNo(at, tzo);
  const l = local(at, tzo);
  if (d === 0) return hm(l);
  if (d === 1) return 'Yesterday';
  if (d > 1 && d <= 6) return wd(l);
  if (l.getUTCFullYear() === local(now, tzo).getUTCFullYear()) return md(l);
  return `${md(l)}, ${l.getUTCFullYear()}`;
}

export function headline(now: number, tzo: number): { weekday: string; day: string; month: string } {
  const l = local(now, tzo);
  return { weekday: WEEKDAYS[l.getUTCDay()], day: String(l.getUTCDate()), month: MONTHS[l.getUTCMonth()] };
}

export function agendaTime(ev: { start: number; all_day: boolean }, now: number, tzo: number): string {
  if (ev.all_day) return 'All day';
  const d = dayNo(ev.start, tzo) - dayNo(now, tzo);
  const l = local(ev.start, tzo);
  if (d === 0) return hm(l);
  if (d === 1) return `Tomorrow ${hm(l)}`;
  if (d > 1 && d <= 6) return `${wd(l)} ${hm(l)}`;
  return `${md(l)} ${hm(l)}`;
}

export function untilLabel(ts: number, now: number, tzo: number): string {
  const d = dayNo(ts, tzo) - dayNo(now, tzo);
  const l = local(ts, tzo);
  if (d <= 0) {
    const h = l.getUTCHours() % 12 || 12;
    const m = l.getUTCMinutes();
    return `until ${h}${m ? ':' + pad(m) : ''} ${l.getUTCHours() < 12 ? 'am' : 'pm'}`;
  }
  if (d <= 6) return `until ${wd(l)}`;
  return `until ${md(l)}`;
}

export function foldDate(at: number, now: number, tzo: number): string {
  const d = dayNo(now, tzo) - dayNo(at, tzo);
  const l = local(at, tzo);
  if (d === 0) return `Today ${hm(l)}`;
  if (d === 1) return `Yesterday ${hm(l)}`;
  if (l.getUTCFullYear() === local(now, tzo).getUTCFullYear()) return `${md(l)}, ${hm(l)}`;
  return `${md(l)}, ${l.getUTCFullYear()}`;
}

export function countLine(open: number, needsYou: number): string {
  if (open <= 0) return 'Nothing open';
  if (needsYou <= 0) return `${open} open`;
  return `${open} open · ${needsYou} ${needsYou === 1 ? 'needs' : 'need'} you`;
}

export function localDay(now: number, tzo: number): string {
  const l = local(now, tzo);
  return `${l.getUTCFullYear()}-${pad(l.getUTCMonth() + 1)}-${pad(l.getUTCDate())}`;
}
