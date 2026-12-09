// Pure logic of the sender categories view (categories.ts).

export const CATS = [
  { id: 'finance', label: 'Finance', key: '1' },
  { id: 'shopping', label: 'Shopping', key: '2' },
  { id: 'travel', label: 'Travel', key: '3' },
  { id: 'dev', label: 'Work & Dev', key: '4' },
  { id: 'social', label: 'Social', key: '5' },
  { id: 'news', label: 'Newsletters', key: '6' },
  { id: 'health', label: 'Health', key: '7' },
  { id: 'civic', label: 'Gov & Utilities', key: '8' },
  { id: 'personal', label: 'Personal', key: '9' },
  { id: 'other', label: 'Other', key: '0' },
] as const;

export type CatAction =
  | { kind: 'set'; category: string; domain: boolean }
  | { kind: 'accept' }
  | { kind: 'clear' }
  | { kind: 'move'; delta: number }
  | { kind: 'pick' }
  | { kind: 'open' }
  | { kind: 'search' };

/** Category id for a digit key code (`Digit3`, `Numpad3`), or null. */
export function digitCategory(code: string): string | null {
  const m = /^(?:Digit|Numpad)(\d)$/.exec(code);
  return m ? (CATS.find((c) => c.key === m[1])?.id ?? null) : null;
}

/** Map a key event to an action; null when the key is not ours. */
export function keyAction(e: { key: string; code: string; shiftKey: boolean }): CatAction | null {
  const category = digitCategory(e.code);
  if (category) return { kind: 'set', category, domain: e.shiftKey };
  if (e.shiftKey) return null;
  switch (e.key) {
    case 'j': case 'ArrowDown': return { kind: 'move', delta: 1 };
    case 'k': case 'ArrowUp': return { kind: 'move', delta: -1 };
    case 'x': return { kind: 'pick' };
    case 'a': return { kind: 'accept' };
    case 'u': return { kind: 'clear' };
    case 'Enter': return { kind: 'open' };
    case '/': return { kind: 'search' };
    default: return null;
  }
}

export const clampIndex = (i: number, n: number): number => (n <= 0 ? -1 : Math.min(Math.max(i, 0), n - 1));

export const catLabel = (id: string): string => CATS.find((c) => c.id === id)?.label ?? id;

/** Toast text: "Finance · ann@x.example" (several: "Finance · 3 senders"). */
export function toastText(category: string, patterns: string[]): string {
  const what = category === 'clear' ? 'Cleared' : catLabel(category);
  return `${what} · ${patterns.length === 1 ? patterns[0] : `${patterns.length} senders`}`;
}

/** Form body for `POST /categories/set`. */
export function setBody(patterns: string[], category: string, cat: string, q: string): string {
  const p = new URLSearchParams();
  for (const x of patterns) p.append('pattern', x);
  p.set('category', category);
  p.set('cat', cat);
  p.set('q', q);
  return p.toString();
}

export const searchHash = (addr: string): string => `#search?q=${encodeURIComponent(`from:${addr}`)}`;

/** fix3: `aria-pressed` of a category button copied into a row (`data-cat` / `data-source`). */
export function pressedIn(id: string, row: { cat?: string; source?: string }): boolean {
  return row.source === 'manual' && row.cat === id;
}
