// Heat map columns (Mon-first weeks) and their spoken summaries. Dates are UTC only.
export interface HeatCell { date: string; n: number; level: number }
export type HeatColumn = (HeatCell | null)[];

const DAY = 86400_000;
const WD = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const MON = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/** "YYYY-MM-DD" to UTC ms. */
export function parseDay(s: string): number {
  const m = /^(\d{4})-(\d\d)-(\d\d)$/.exec(s);
  if (!m) throw new Error(`bad day ${s}`);
  return Date.UTC(+m[1], +m[2] - 1, +m[3]);
}
export const fmtDay = (ms: number): string => new Date(ms).toISOString().slice(0, 10);
export const addDays = (s: string, d: number): string => fmtDay(parseDay(s) + d * DAY);
/** 0 = Monday .. 6 = Sunday. */
const monIndex = (ms: number): number => (new Date(ms).getUTCDay() + 6) % 7;

export function weeks(firstDay: string, days: number[], levels: number[]): HeatColumn[] {
  const start = parseDay(firstDay);
  const lead = monIndex(start);
  const cells: HeatColumn = [...Array<null>(lead).fill(null)];
  days.forEach((n, i) => cells.push({ date: fmtDay(start + i * DAY), n, level: levels[i] ?? 0 }));
  while (cells.length % 7) cells.push(null);
  const out: HeatColumn[] = [];
  for (let i = 0; i < cells.length; i += 7) out.push(cells.slice(i, i + 7));
  return out;
}

const dayText = (ms: number) => `${new Date(ms).getUTCDate()} ${MON[new Date(ms).getUTCMonth()]}`;
const emails = (n: number) => `${n} ${n === 1 ? 'email' : 'emails'}`;

/** "Week of 3 Nov: 42 emails, busiest Tue 12" */
export function columnSummary(col: HeatColumn): string {
  const first = col.findIndex((c) => c);
  if (first < 0) return 'No days';
  const monday = parseDay(col[first]!.date) - first * DAY;
  const head = `Week of ${dayText(monday)}`;
  const cells = col.filter((c): c is HeatCell => !!c);
  const total = cells.reduce((s, c) => s + c.n, 0);
  if (!total) return `${head}: no emails`;
  const best = cells.reduce((b, c) => (c.n > b.n ? c : b));
  const ms = parseDay(best.date);
  return `${head}: ${emails(total)}, busiest ${WD[new Date(ms).getUTCDay()]} ${new Date(ms).getUTCDate()}`;
}
