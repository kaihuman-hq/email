// Pure part of the quick tooltips (tooltip.ts): "Done (e)" -> text "Done", key "E".

export interface Tip { text: string; key: string }

// One key, a modifier and a key, or a two-key chord (`g o`, `f u`, `* a`); several split by commas.
const KEY = /^(?:(?:shift|ctrl|cmd|⌘|alt)[+ ])?(?:\S|esc|enter|tab|space)$|^[gf*] \S$/i;

/** Split a title into its text and a trailing key in brackets, when the bracket holds keys only. */
export function parseTip(title: string): Tip {
  const m = /^(.*\S)\s*\(([^()]+)\)\.?$/.exec(title.trim());
  if (!m || !m[2]!.split(',').every((k) => KEY.test(k.trim()))) return { text: title.trim(), key: '' };
  const key = m[2]!.split(',').map((k) => k.trim()).map((k) => (k.length === 1 ? k.toUpperCase() : k.replace('+', ' '))).join(', ');
  return { text: m[1]!, key };
}

/** Milliseconds before a tip shows: quick again right after another tip (pointer moving along a bar). */
export const tipDelay = (now: number, warmUntil: number): number => (now < warmUntil ? 0 : 450);

/** Top-left of a tip of `w` x `h` for an anchor rect: centred below, above near the bottom, kept on screen. */
export function place(r: { top: number; bottom: number; left: number; width: number }, w: number, h: number, vw: number, vh: number): { x: number; y: number } {
  const below = r.bottom + 6 + h <= vh - 4;
  const y = below ? r.bottom + 6 : Math.max(4, r.top - 6 - h);
  const x = Math.min(vw - w - 4, Math.max(4, r.left + r.width / 2 - w / 2));
  return { x: Math.round(x), y: Math.round(y) };
}
