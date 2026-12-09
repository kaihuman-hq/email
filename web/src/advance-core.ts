// v20 WP-C: auto-advance in the reader (pure). `pref:advance` = next (default) | previous | list.
export interface Item { id: string; head: boolean }
export type Advance = 'next' | 'previous' | 'list';

export const advancePref = (v: string | null | undefined): Advance => (v === 'previous' || v === 'list' ? v : 'next');

/** Thread to open after the open one left (`null`: back to the list). Skips stack heads; no wrap. */
export function advanceTarget(rows: Item[], current: string, pref: string | null | undefined): string | null {
  const p = advancePref(pref);
  if (p === 'list') return null;
  const i = rows.findIndex((r) => !r.head && r.id === current);
  if (i < 0) return null;
  const d = p === 'next' ? 1 : -1;
  for (let j = i + d; j >= 0 && j < rows.length; j += d) if (!rows[j]!.head) return rows[j]!.id;
  return null;
}

/** Threads worth prefetching around the cursor: itself (unless a stack head), then the previous and
 * next thread rows (heads skipped). */
export function neighbours(rows: Item[], current: string): string[] {
  const i = rows.findIndex((r) => r.id === current);
  if (i < 0) return [];
  const out: string[] = [];
  if (!rows[i]!.head) out.push(rows[i]!.id);
  for (let j = i - 1; j >= 0; j--) if (!rows[j]!.head) { out.push(rows[j]!.id); break; }
  for (let j = i + 1; j < rows.length; j++) if (!rows[j]!.head) { out.push(rows[j]!.id); break; }
  return out;
}
