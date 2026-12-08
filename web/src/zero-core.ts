// Inbox-zero game: pure helpers (see zero.ts).

export interface Tick {
  on: boolean;
  open: number;
  zero: boolean;
  first_today: boolean;
  streak: number;
  best: number;
  peak: number;
}

/** Local calendar day `YYYY-MM-DD` (the server has no time zone). */
export function localDay(d: Date): string {
  const p = (n: number): string => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

/** The line to show once per local day when zero is reached; null when nothing to celebrate. */
export function celebrate(t: Tick, lastShownDay: string | null, today: string): string | null {
  if (!t.on || !t.zero || !t.first_today || lastShownDay === today) return null;
  const from = t.peak > 0 ? `From ${t.peak} to zero` : 'Inbox zero';
  return t.streak > 1 ? `${from} · day ${t.streak}` : from;
}
