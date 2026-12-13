// Zero's streak dots: the last `n` local days, oldest first. The API gives the current streak
// (days in a row ending today) and the best, no history, so the dots are the streak's tail.

export interface DayDot { label: string; on: boolean; today: boolean }

const INITIAL = ['S', 'M', 'T', 'W', 'T', 'F', 'S'];

export function streakDots(streak: number, today: Date, n = 7): DayDot[] {
  const out: DayDot[] = [];
  for (let i = n - 1; i >= 0; i--) {
    const d = new Date(today.getFullYear(), today.getMonth(), today.getDate() - i);
    out.push({ label: INITIAL[d.getDay()], on: i < streak, today: i === 0 });
  }
  return out;
}

/** "Day 7" / "7 days in a row" wording under the number. */
export function streakWords(streak: number, best: number): string {
  const run = streak === 1 ? 'First day at zero' : `${streak} days in a row`;
  return best > streak ? `${run} · best ${best}` : streak > 1 ? `${run} · your best` : run;
}
