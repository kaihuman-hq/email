// Re-render server (UTC) dates in the viewer's local time zone, same rules as the server:
// time today, "Yesterday", weekday within a week, "Nov 3" this year, else "Mar 2, 2024".
const day = (d: Date) => Math.floor((d.getTime() - d.getTimezoneOffset() * 60_000) / 86_400_000);

export function formatRelative(ts: number, now = new Date(), long = false): string {
  const d = new Date(ts * 1000);
  const diff = day(now) - day(d);
  const hm = d.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
  let s: string;
  if (diff === 0) return hm;
  if (diff === 1) s = 'Yesterday';
  else if (diff > 1 && diff < 7) s = d.toLocaleDateString(undefined, { weekday: long ? 'long' : 'short' });
  else if (d.getFullYear() === now.getFullYear()) s = d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
  else s = d.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
  return long ? `${s}, ${hm}` : s;
}

export function localizeTimes(root: ParentNode): void {
  const now = new Date();
  root.querySelectorAll<HTMLTimeElement>('time[data-ts]').forEach((t) => {
    const ts = Number(t.dataset.ts);
    if (!Number.isFinite(ts)) return;
    t.textContent = formatRelative(ts, now, t.hasAttribute('data-long'));
    t.title = new Date(ts * 1000).toLocaleString();
  });
}
