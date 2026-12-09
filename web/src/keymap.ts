// The one table of keyboard shortcuts: `keymap.json` (also read by the server's help.rs for the
// calendar column). The `?` dialog and the hint bar render from it (help.ts), the palette takes its
// key hints from it by id, and keymap.test.ts checks it against the key handlers' source.
// `keys`: alternatives separated by ' / ', each a chord of space-separated parts ('g x', 'Shift D',
// 'Ctrl/⌘ K'); 'a…b' stands for a range of single characters ('1…6'). `remap: true` rows can be
// moved to another single key in Settings (keymap-core.ts); the first alternative is replaced.
import rows from './keymap.json' with { type: 'json' };
import { type Key, type Remap, displayKeys, mapKeys, effectiveKey as effective, parseRemap } from './keymap-core.ts';

export type { Key, When } from './keymap-core.ts';
export const KEYMAP: Key[] = rows as Key[];

/** The user's remap (pref `keymap`, mirrored to localStorage by settings.ts). */
export function remap(): Remap {
  try { return parseRemap(localStorage.getItem('pref:keymap')); } catch { return {}; }
}
/** Keys of a row as shown now (remap applied); palette hints use this by id. */
export function keyOf(id: string): string {
  const row = KEYMAP.find((r) => r.id === id);
  if (!row) throw new Error(`unknown key id ${id}`);
  return displayKeys(row, remap(), KEYMAP);
}
/** The single key now bound to a remappable id. */
export function effectiveKey(id: string): string {
  return effective(id, remap(), KEYMAP);
}
/** Any key string (hint bar) with the remap applied. */
export const shown = (keys: string): string => mapKeys(keys, remap(), KEYMAP);
export { displayKeys };

export interface Hint { keys: string; label: string }
/** The hint bar under the list; `spacer` splits left and right. */
export const HINTS: (Hint | 'spacer')[] = [
  { keys: '↓ / ↑', label: 'move' },
  { keys: 'Enter', label: 'open' },
  { keys: 'e', label: 'done' },
  { keys: 'x', label: 'select' },
  { keys: 'l', label: 'label' },
  { keys: 'm', label: 'move' },
  { keys: 'z', label: 'undo' },
  { keys: 'f u', label: 'filter' },
  'spacer',
  { keys: 'v', label: 'preview' },
  { keys: '?', label: 'all keys' },
];

/** Display form of one key part. */
export const SHOWN: Record<string, string> = { Enter: '↵', Space: 'Space' };

/** Alternatives of a `keys` string, ranges expanded; each is a list of chord parts. */
export function alternatives(keys: string): string[][] {
  const out: string[][] = [];
  for (const alt of keys.split(' / ')) {
    const m = /^(.)…(.)$/u.exec(alt);
    if (m) {
      for (let c = m[1]!.charCodeAt(0); c <= m[2]!.charCodeAt(0); c++) out.push([String.fromCharCode(c)]);
    } else out.push(alt.split(' '));
  }
  return out;
}
