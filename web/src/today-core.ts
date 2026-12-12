// Today view (`/today`, server: web/today.rs): pure helpers.

/** Views that need the browser's offset: Today and Home. */
export function isTodayPath(path: string): boolean {
  return /^\/(today|home)(\?|$)/.test(path);
}

/** Drop every `tzo` from a path's query (htmx appends the parameter itself, so a second one would be a 400). */
export function stripTzo(path: string): string {
  const q = path.indexOf('?');
  if (q < 0) return path;
  const kept = path.slice(q + 1).split('&').filter((kv) => kv !== '' && kv.split('=')[0] !== 'tzo');
  return kept.length ? `${path.slice(0, q)}?${kept.join('&')}` : path.slice(0, q);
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
