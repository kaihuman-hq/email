// Agenda grouping by local day. `tzo` is a getTimezoneOffset value (UTC minus local, minutes);
// `tzoAt(unix)` gives each timestamp its own offset (DST). All-day events are dates: they use UTC.
import type { AgendaEvent } from '../api/types.ts';
import type { AgendaItem2 } from '../api/types-triage.ts';

export interface DayGroup { day: string; label: string; items: AgendaItem2[] }

const DAY = 86400;
const WD = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const MON = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const iso = (secs: number) => new Date(secs * 1000).toISOString().slice(0, 10);
const dayNo = (secs: number) => Math.floor(secs / DAY);
const fromNo = (n: number) => iso(n * DAY);

export function groupByDay(
  items: readonly AgendaItem2[], tzo: number, now: number, days = 14, tzoAt?: (unix: number) => number,
): DayGroup[] {
  const off = (t: number) => (tzoAt ? tzoAt(t) : tzo);
  const local = (t: number) => t - off(t) * 60;
  const today = dayNo(local(now));
  const buckets = new Map<number, AgendaItem2[]>();
  const put = (n: number, it: AgendaItem2) => {
    if (n < today || n >= today + days) return;
    (buckets.get(n) ?? buckets.set(n, []).get(n)!).push(it);
  };
  for (const it of items) {
    if (it.all_day) {
      const s = dayNo(it.start);
      const e = Math.max(s + 1, Math.ceil(it.end / DAY));
      for (let n = s; n < e; n++) put(n, it);
    } else put(dayNo(local(it.start)), it);
  }
  return [...buckets.keys()].sort((a, b) => a - b).map((n) => {
    const d = new Date(n * DAY * 1000);
    const label = n === today ? 'Today' : n === today + 1 ? 'Tomorrow' : `${WD[d.getUTCDay()]} ${d.getUTCDate()} ${MON[d.getUTCMonth()]}`;
    const its = buckets.get(n)!.sort((a, b) => Number(b.all_day) - Number(a.all_day) || a.start - b.start);
    return { day: fromNo(n), label, items: its };
  });
}

/** v1 home agenda events have no id: make a stable synthetic one. */
export function fromHome(events: readonly AgendaEvent[]): AgendaItem2[] {
  return events.map((e, i) => ({ id: `home-${e.start}-${i}`, start: e.start, end: e.end, all_day: e.all_day, title: e.title, ...(e.where ? { where: e.where } : {}) }));
}
