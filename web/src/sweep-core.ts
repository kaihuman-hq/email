// Pure helpers of the Sweep view (zero plan F1, WP-D), tested in sweep-core.test.ts.

export type Action = 'done' | 'delete' | 'delete_after' | 'move' | 'unsub_delete' | 'snooze' | 'keep';

/** A suggested / alternative action of a batch (`suggest`, `alts[]` in the API). */
export interface Act {
  action: Action | string;
  to?: string;
  days?: number;
  until?: number;
}

export interface BatchRef {
  id: string;
  ids: number[];
  suggest: Act;
}

/** What a key in the Sweep view does. `suggest` = the batch's suggested action. */
export type KeyAct =
  | { kind: 'act'; action: Action | 'suggest' }
  | { kind: 'rule' }
  | { kind: 'move'; delta: number }
  | { kind: 'expand' }
  | { kind: 'undo' };

const KEYS: Record<string, KeyAct> = {
  Enter: { kind: 'act', action: 'suggest' },
  e: { kind: 'act', action: 'suggest' },
  '#': { kind: 'act', action: 'delete' },
  d: { kind: 'act', action: 'done' },
  m: { kind: 'act', action: 'move' },
  u: { kind: 'act', action: 'unsub_delete' },
  s: { kind: 'act', action: 'keep' },
  ArrowRight: { kind: 'act', action: 'keep' },
  r: { kind: 'rule' },
  j: { kind: 'move', delta: 1 },
  ArrowDown: { kind: 'move', delta: 1 },
  k: { kind: 'move', delta: -1 },
  ArrowUp: { kind: 'move', delta: -1 },
  ' ': { kind: 'expand' },
  z: { kind: 'undo' },
};

export function keyAction(key: string): KeyAct | null {
  return Object.prototype.hasOwnProperty.call(KEYS, key) ? KEYS[key]! : null;
}

export function estimateText(secs: number): string {
  if (secs < 60) return 'under a minute';
  return `about ${Math.round(secs / 60)} min`;
}

const plural = (n: number, one: string, many: string): string => `${n} ${n === 1 ? one : many}`;

/** Header line: "6 batches · 41 mails · about 2 min". */
export function headText(batches: number, mails: number, secs: number): string {
  return `${plural(batches, 'batch', 'batches')} · ${plural(mails, 'mail', 'mails')} · ${estimateText(secs)}`;
}

/** Index of the batch to focus after `acted` left the list (`ids` still holds it); -1 = none left. */
export function nextFocus(ids: string[], acted: string): number {
  const i = ids.indexOf(acted);
  const left = ids.length - (i >= 0 ? 1 : 0);
  if (left <= 0) return -1;
  return Math.min(Math.max(i, 0), left - 1);
}

/** Bounded last-in-first-out stack of undo entries. */
export class UndoStack<T> {
  private items: T[] = [];
  private cap: number;
  constructor(cap = 20) { this.cap = cap; }
  push(x: T): void {
    this.items.push(x);
    if (this.items.length > this.cap) this.items.shift();
  }
  pop(): T | undefined { return this.items.pop(); }
  get size(): number { return this.items.length; }
}

/** Form fields of `POST /sweep/act` (same fields as the API op `sweep`). */
export function actBody(b: BatchRef, action: Action | 'suggest', rule: boolean): Record<string, string> {
  const a: Act = action === 'suggest' ? b.suggest : action === 'move' ? { action: 'move', to: b.suggest.to ?? 'feed' } : { action };
  const out: Record<string, string> = { batch: b.id, ids: b.ids.join(','), action: String(a.action) };
  if (a.to && a.action === 'move') out.to = a.to;
  if (a.days != null) out.days = String(a.days);
  if (a.until != null) out.until = String(a.until);
  out.rule = rule ? '1' : '0';
  return out;
}

const CONT: Record<string, string> = { feed: 'Feed', 'paper-trail': 'Records', records: 'Records', done: 'Done', 'needs-answer': 'Needs answer', waiting: 'Waiting' };

export function actionLabel(a: Act): string {
  switch (a.action) {
    case 'done': return 'Done';
    case 'delete': return 'Delete';
    case 'delete_after': return `Delete after ${a.days ?? 7} days`;
    case 'move': return `Move to ${CONT[a.to ?? 'feed'] ?? a.to}`;
    case 'unsub_delete': return 'Unsubscribe + delete';
    case 'snooze': return 'Snooze 1 week';
    case 'keep': return 'Keep';
    default: return String(a.action);
  }
}

/** Toast after a batch action. */
export function doneText(title: string, n: number, a: Act): string {
  switch (a.action) {
    case 'keep': return `${title}: kept for today`;
    case 'delete': case 'unsub_delete': return `${title}: ${n} deleted`;
    case 'delete_after': return `${title}: ${n} to delete in ${a.days ?? 7} days`;
    case 'move': return `${title}: ${n} moved to ${CONT[a.to ?? 'feed'] ?? a.to}`;
    case 'snooze': return `${title}: ${n} snoozed`;
    default: return `${title}: ${n} done`;
  }
}

/** Hint bar while the Sweep view is open: keymap row id (`when: sweep`) and its short label. */
export const HINT_IDS: [string, string][] = [
  ['sweep:Enter / e', 'suggested'],
  ['sweep:#', 'delete'],
  ['sweep:d', 'done'],
  ['sweep:m', 'to Feed'],
  ['sweep:s / →', 'skip'],
  ['sweep:r', '+ rule'],
  ['sweep:Space', 'show mail'],
  ['sweep:z', 'undo'],
];

/** Sweep hints from the key table: rows of `when: sweep` named in `HINT_IDS`, keys via `keysOf` (remap). */
export function sweepHints<R extends { id: string; when: string }>(rows: R[], keysOf: (r: R) => string): { keys: string; label: string }[] {
  const out: { keys: string; label: string }[] = [];
  for (const [id, label] of HINT_IDS) {
    const r = rows.find((x) => x.id === id && x.when === 'sweep');
    if (r) out.push({ keys: keysOf(r), label });
  }
  return out;
}
