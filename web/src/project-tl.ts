// Sent timeline of the Projects view: pure helpers (projects chunk only), tested in project-tl.test.ts.

const dayNo = (d: Date): number => Math.floor((d.getTime() - d.getTimezoneOffset() * 60_000) / 86_400_000);

/** Sent-timeline date (local): clock time today, "Yesterday", weekday within a week, "Dec 3", else with the year. */
export function tlDay(ts: number, now = new Date()): string {
  const d = new Date(ts * 1000);
  const diff = dayNo(now) - dayNo(d);
  if (diff <= 0) return d.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
  if (diff === 1) return 'Yesterday';
  if (diff < 7) return d.toLocaleDateString(undefined, { weekday: 'short' });
  const o: Intl.DateTimeFormatOptions = d.getFullYear() === now.getFullYear() ? { month: 'short', day: 'numeric' } : { year: 'numeric', month: 'short', day: 'numeric' };
  return d.toLocaleDateString(undefined, o);
}
