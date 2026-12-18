// Pure key-remap logic (fix WP-4): which rows can move, what a pressed key means, how keys show.
export type When = 'any' | 'list' | 'reader' | 'compose' | 'screener' | 'zen' | 'search' | 'calendar' | 'dialog' | 'categories' | 'sweep';

export interface Key {
  id: string;
  keys: string;
  label: string;
  group: string;
  when: When;
  remap?: boolean;
  /** Explicit namespace (reader, categories, cal-dialog); else derived from `when` / `keys`. */
  ns?: Ns;
}

/** Pref `keymap`: { id: key }. */
/** Key namespace of a row: a remap only competes with keys of its own namespace. */
export type Ns = 'main' | 'calendar' | 'compose' | 'f' | 'reader' | 'categories' | 'cal-dialog' | 'sweep';

export type Remap = Record<string, string>;

/** Namespace of a row: calendar and composer keys and the second key of an `f` chord have their own. */
export function nsOf(row: Key): Ns {
  if (row.ns) return row.ns;
  if (row.when === 'calendar') return 'calendar';
  if (row.when === 'compose') return 'compose';
  return row.keys.startsWith('f ') ? 'f' : 'main';
}

/** Composer and `f` keys are matched case-insensitively (Ctrl+Shift+D arrives as `D`). */
const fold = (ns: Ns, c: string): string => (ns === 'compose' || ns === 'f' ? c.toLowerCase() : c);

/** The single character a remappable row is bound to by default: the last part of its first alternative. */
export const origKey = (row: Key): string => {
  const last = row.keys.split(' / ')[0]!.split(' ').pop()!;
  return fold(nsOf(row), last);
};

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

/** original char -> new char, for the remapped rows of one namespace. */
export function charMap(map: Remap, rows: Key[], ns: Ns = 'main'): Map<string, string> {
  const m = new Map<string, string>();
  for (const r of rows) {
    const to = map[r.id];
    if (r.remap && to && nsOf(r) === ns && fold(ns, to) !== origKey(r)) m.set(origKey(r), fold(ns, to));
  }
  return m;
}

/** The key now bound to row `id` (its default when not remapped). */
export function effectiveKey(id: string, map: Remap, rows: Key[]): string {
  const r = rows.find((x) => x.id === id);
  if (!r) return '';
  return charMap(map, rows, nsOf(r)).get(origKey(r)) ?? origKey(r);
}

/** Keys of a row for display: the remappable character of each alternative follows the remap. */
export function displayKeys(row: Key, map: Remap, rows: Key[]): string {
  return mapKeys(row.keys, map, rows, nsOf(row));
}

/** `keys` with the remappable character of each alternative replaced (single key; `f x`; `Ctrl/⌘ Shift X`). */
export function mapKeys(keys: string, map: Remap, rows: Key[], ns?: Ns): string {
  const cms = new Map<Ns, Map<string, string>>();
  const cm = (n: Ns) => cms.get(n) ?? cms.set(n, charMap(map, rows, n)).get(n)!;
  return keys.split(' / ').map((alt) => {
    const parts = alt.split(' ');
    const last = parts[parts.length - 1]!;
    if (last.length !== 1) return alt;
    // Which namespace an alternative belongs to: `x`, `Shift X` (the row's own), `f x`, `Ctrl/⌘ Shift X`.
    const own: Ns = ns ?? 'main';
    const shape: Ns | null = parts.length === 1 || (parts.length === 2 && parts[0] === 'Shift') ? own : parts[0] === 'f' && parts.length === 2 ? 'f' : parts[0] === 'Ctrl/⌘' ? 'compose' : null;
    if (!shape || (ns && ns !== shape)) return alt;
    const to = cm(shape).get(fold(shape, last));
    if (!to) return alt;
    if (shape === 'compose') parts[parts.length - 1] = to.toUpperCase();
    else if (parts[0] === 'Shift') return /^[A-Z]$/.test(to) ? `Shift ${to}` : to;
    else parts[parts.length - 1] = to;
    return parts.join(' ');
  }).join(' / ');
}

/** What a pressed single key means: its original (remapped target), 'dead' (a freed original) or itself. */
export function translateKey(key: string, map: Remap, rows: Key[], ns: Ns = 'main'): string | 'dead' {
  const cm = charMap(map, rows, ns);
  const k = fold(ns, key);
  for (const [orig, to] of cm) if (to === k) return orig;
  return cm.has(k) ? 'dead' : k;
}

/** Tracks `g` / `*` chord windows for listeners outside `islands/keys.ts`: `step` is true for the second key. */
export function chordTracker(ms = 1500): { step(key: string, now: number): boolean } {
  let at = 0;
  return {
    step(key, now) {
      if (at && now - at < ms) { at = 0; return true; }
      at = key === 'g' || key === '*' ? now : 0;
      return false;
    },
  };
}
