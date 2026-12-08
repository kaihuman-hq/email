// Calendar key map (r2 D6), pure. `calendar/keys.ts` calls it from a capture listener; null = let the
// key fall through to the mail keys (`islands/keys.ts`), so `g x`, `/`, `?`, `.`, Ctrl/⌘ K and digits keep working.

export type Action =
  | 'day' | 'week' | 'month' | 'today' | 'next' | 'prev'
  | 'left' | 'right' | 'up' | 'down' | 'tab' | 'shift-tab'
  | 'open' | 'edit' | 'new' | 'quick' | 'delete' | 'yes' | 'no' | 'maybe' | 'undo' | 'refresh' | 'escape';

export interface KeyInput { key: string; shift?: boolean; ctrl?: boolean; meta?: boolean; alt?: boolean }
/** typing: focus in a field; dialog: a modal is open; pane: a thread is open; gArmed: `g` was the previous key. */
export interface KeyCtx { typing?: boolean; dialog?: boolean; pane?: boolean; gArmed?: boolean }

const TABLE: Record<string, Action> = {
  d: 'day', w: 'week', m: 'month', t: 'today', j: 'next', k: 'prev',
  ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down',
  Tab: 'tab', Enter: 'open', o: 'open', e: 'edit', c: 'new', q: 'quick',
  '#': 'delete', Delete: 'delete', Backspace: 'delete',
  y: 'yes', n: 'no', M: 'maybe', z: 'undo', r: 'refresh', Escape: 'escape',
};

export function keyAction(k: KeyInput, ctx: KeyCtx = {}): Action | null {
  if (ctx.typing || ctx.dialog || ctx.pane || ctx.gArmed) return null;
  if (k.ctrl || k.meta || k.alt) return null;
  if (k.key === 'Tab') return k.shift ? 'shift-tab' : 'tab';
  // Shifted letters are other commands (`M` = maybe, `Shift Z` = zen, `Shift O` ...): only the exact key counts.
  return TABLE[k.key] ?? null;
}
