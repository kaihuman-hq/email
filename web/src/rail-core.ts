// Right rail (agenda) collapse state: pure parts (rail-core.test.ts).
export const RAIL_KEY = 'rail-open';

/** Collapsed unless the stored value is exactly "1" (twin of the check in public/theme-init.js). */
export function railOpen(stored: string | null): boolean {
  return stored === '1';
}

export function railLabel(open: boolean): string {
  return open ? 'Hide next 7 days' : 'Show next 7 days';
}

/** Events in the section whose day is today (0 when there is none). */
export function todayCount(days: { day: string; n: number }[], today: string | null): number {
  return days.find((d) => d.day === today)?.n ?? 0;
}
