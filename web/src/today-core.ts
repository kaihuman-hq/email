// Today view (`/today`, server: web/today.rs): pure helpers.

export function isTodayPath(path: string): boolean {
  return path === '/today' || path.startsWith('/today?');
}

/** `offset` = `Date.getTimezoneOffset()` (minutes; local = UTC - offset). */
export function withTzo(parameters: Record<string, string>, offset: number): void {
  parameters.tzo = String(Math.round(offset));
}

/** Thread sections in reading order (the order the server renders them). */
export const SECTIONS = ['needs', 'todo', 'due', 'stale'] as const;

/**
 * Next section for `[` `]` / Tab: only sections that are on the page and have rows, wrapping.
 * `current` not in `present` starts at the first (or last, going back).
 */
export function stepSection(present: readonly string[], current: string, dir: 1 | -1): string | null {
  const order = SECTIONS.filter((s) => present.includes(s));
  if (order.length === 0) return null;
  const i = order.indexOf(current as (typeof SECTIONS)[number]);
  if (i < 0) return dir === 1 ? order[0]! : order[order.length - 1]!;
  return order[(i + dir + order.length) % order.length]!;
}
