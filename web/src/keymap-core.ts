// Pure key-remap logic (fix WP-4): which rows can move, what a pressed key means, how keys show.
export type When = 'any' | 'list' | 'reader' | 'compose' | 'screener' | 'zen' | 'search' | 'calendar';

export interface Key {
  id: string;
  keys: string;
  label: string;
  group: string;
  when: When;
  remap?: boolean;
}

/** Pref `keymap`: { id: key }. */
export type Remap = Record<string, string>;

/** The single character a remappable row is bound to by default (its first alternative). */
export const origKey = (row: Key): string => row.keys.split(' / ')[0]!;

export function parseRemap(raw: string | null | undefined): Remap {
  if (!raw) return {};
  try {
    const v: unknown = JSON.parse(raw);
    if (!v || typeof v !== 'object' || Array.isArray(v)) return {};
    const out: Remap = {};
    for (const [k, x] of Object.entries(v)) if (typeof x === 'string' && [...x].length === 1) out[k] = x;
    return out;
  } catch { return {}; }
}

/** original char -> new char, for the remapped rows of the table. */
export function charMap(map: Remap, rows: Key[]): Map<string, string> {
  const m = new Map<string, string>();
  for (const r of rows) {
    const to = map[r.id];
    if (r.remap && to && to !== origKey(r)) m.set(origKey(r), to);
  }
  return m;
}

/** The key now bound to row `id` (its default when not remapped). */
export function effectiveKey(id: string, map: Remap, rows: Key[]): string {
  const r = rows.find((x) => x.id === id);
  if (!r) return '';
  return charMap(map, rows).get(origKey(r)) ?? origKey(r);
}

/** Keys of a row for display: single-character alternatives follow the remap (not in calendar / composer). */
export function displayKeys(row: Key, map: Remap, rows: Key[]): string {
  if (row.when === 'calendar' || row.when === 'compose') return row.keys;
  return mapKeys(row.keys, map, rows);
}

/** `keys` with single-character alternatives replaced by their remap. */
export function mapKeys(keys: string, map: Remap, rows: Key[]): string {
  const cm = charMap(map, rows);
  if (!cm.size) return keys;
  return keys.split(' / ').map((a) => (a.length === 1 ? cm.get(a) ?? a : a)).join(' / ');
}

/** What a pressed single key means: its original (remapped target), 'dead' (a freed original) or itself. */
export function translateKey(key: string, map: Remap, rows: Key[]): string | 'dead' {
  const cm = charMap(map, rows);
  for (const [orig, to] of cm) if (to === key) return orig;
  return cm.has(key) ? 'dead' : key;
}
