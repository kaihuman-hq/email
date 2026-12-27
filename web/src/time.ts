// Re-render server (UTC) dates in the viewer's local time zone, same rules as the server:
// "now", "10min ago", "~ 3h ago", "yesterday 2am", "Sat 2pm", "Nov 3" this year, else
// "Mar 2, 2024". The exact date and time go in the title (hover).
const day = (d: Date) => Math.floor((d.getTime() - d.getTimezoneOffset() * 60_000) / 86_400_000);
const h12 = new Intl.DateTimeFormat(undefined, { hour: 'numeric' }).resolvedOptions().hour12 !== false;

/** "2am" / "2:30pm", or "14:30" where the locale uses a 24-hour clock. */
function clock(d: Date): string {
  const [h, m] = [d.getHours(), d.getMinutes()];
  const mm = String(m).padStart(2, '0');
  if (!h12) return `${h}:${mm}`;
  return `${((h + 11) % 12) + 1}${m ? `:${mm}` : ''}${h < 12 ? 'am' : 'pm'}`;
}

import { formatFuture } from './when';

// One formatter per option set: `toLocale*String(…, options)` builds a new one per call, which was
// ~20 ms of a view switch at 4x CPU (cleanup round).
const fmts = new Map<string, Intl.DateTimeFormat>();
const fmt = (o: Intl.DateTimeFormatOptions): Intl.DateTimeFormat => {
  const k = JSON.stringify(o);
  let f = fmts.get(k);
  if (!f) fmts.set(k, (f = new Intl.DateTimeFormat(undefined, o)));
  return f;
};
const FULL: Intl.DateTimeFormatOptions = { year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', second: 'numeric' };

export function formatRelative(ts: number, now = new Date(), long = false): string {
  const d = new Date(ts * 1000);
  if (d > now) return formatFuture(d, now);
  const diff = day(now) - day(d);
  const secs = Math.floor(now.getTime() / 1000) - ts;
  if (long) {
    const hm = fmt({ hour: 'numeric', minute: '2-digit' }).format(d);
    if (diff === 0) return hm;
    if (diff === 1) return `Yesterday, ${hm}`;
    const opts: Intl.DateTimeFormatOptions = diff < 7 ? { weekday: 'long' }
      : d.getFullYear() === now.getFullYear() ? { month: 'short', day: 'numeric' } : { year: 'numeric', month: 'short', day: 'numeric' };
    return `${fmt(opts).format(d)}, ${hm}`;
  }
  if (secs >= 0 && secs < 60) return 'now';
  if (secs >= 60 && secs < 3600) return `${Math.floor(secs / 60)}min ago`;
  if (secs >= 3600 && (secs < 43_200 || diff === 0)) return `~ ${Math.round(secs / 3600)}h ago`;
  if (diff === 0) return clock(d);
  if (diff === 1) return `yesterday ${clock(d)}`;
  if (diff > 1 && diff < 7) return `${fmt({ weekday: 'short' }).format(d)} ${clock(d)}`;
  if (d.getFullYear() === now.getFullYear()) return fmt({ month: 'short', day: 'numeric' }).format(d);
  return fmt({ year: 'numeric', month: 'short', day: 'numeric' }).format(d);
}

export function localizeTimes(root: ParentNode): void {
  const now = new Date();
  root.querySelectorAll<HTMLTimeElement>('time[data-ts]').forEach((t) => {
    const ts = Number(t.dataset.ts);
    if (!Number.isFinite(ts)) return;
    // Write only what changed: each write restyles the element (native-feel P1).
    const text = formatRelative(ts, now, t.hasAttribute('data-long'));
    if (t.textContent !== text) t.textContent = text;
    const tip = fmt(FULL).format(new Date(ts * 1000));
    if (t.title !== tip) t.title = tip;
  });
}
