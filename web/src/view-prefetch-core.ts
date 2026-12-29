// v22 WP-A: which list views to fetch ahead into the list cache, and how often (pure).

/** Views reached by `g o` / `g h` / `g f` / `g w` / `g a` and the tab bar, then `g z` / `g c` (fix2: their
 *  first visit paints a copy too). `/today` carries the time zone. */
export function targets(current: string, tzo: number): string[] {
  const path = (u: string) => u.split('?')[0]!;
  const cur = path(current);
  return ['/overview', `/today?tzo=${Math.round(tzo)}`, '/containers/feed', '/containers/waiting', '/containers/needs-answer', '/zen', '/categories']
    .filter((u) => path(u) !== cur);
}

/** At most one run per `ms`; `now` in ms. */
export class Gate {
  private last = -Infinity;
  private ms: number;
  constructor(ms: number) { this.ms = ms; }
  /** ms until [`ok`] would pass (0 = now). */
  wait(now: number): number {
    return Math.max(0, this.last + this.ms - now);
  }
  ok(now: number): boolean {
    if (now - this.last < this.ms) return false;
    this.last = now;
    return true;
  }
}
