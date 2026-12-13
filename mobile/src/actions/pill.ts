// Pill store: two slots (pill-core: `action` and `send`), one pill each, readable from React with
// usePills(). A new action replaces only the action pill, never the send pill.
import { useSyncExternalStore } from 'react';
import { replaces, slotOf, type Pill, type PillSlot } from './pill-core.ts';

export interface Pills { action: Pill | null; send: Pill | null }

let cur: Pills = { action: null, send: null };
let seq = 0;
const timers: Record<PillSlot, ReturnType<typeof setTimeout> | undefined> = { action: undefined, send: undefined };
const subs = new Set<() => void>();
const emit = () => subs.forEach((f) => f());

function set(slot: PillSlot, p: Pill | null) {
  cur = { ...cur, [slot]: p };
  clearTimeout(timers[slot]);
  timers[slot] = undefined;
}

export type NewPill = Omit<Pill, 'id' | 'from' | 'until'> & { ms?: number; until?: number };

/** Show a pill in its slot; returns its id, or null when the rule kept the current one. */
export function showPill(p: NewPill): number | null {
  const now = Date.now();
  const next: Pill = { ...p, id: ++seq, from: now, until: p.until ?? now + (p.ms ?? 4000) };
  const slot = slotOf(next.kind);
  if (!replaces(cur[slot], next, now)) return null;
  set(slot, next);
  timers[slot] = setTimeout(() => { if (cur[slot]?.id === next.id) { set(slot, null); emit(); } }, Math.max(0, next.until - now));
  emit();
  return next.id;
}

/** Remove a pill: the one with `id` (either slot), or both when no id is given. */
export function hidePill(id?: number) {
  let changed = false;
  for (const slot of ['action', 'send'] as const) {
    const p = cur[slot];
    if (p && (id === undefined || p.id === id)) { set(slot, null); changed = true; }
  }
  if (changed) emit();
}

/** Clear one slot (e.g. Zero drops the last action's pill but keeps a running send undo). */
export function hideSlot(slot: PillSlot) {
  if (!cur[slot]) return;
  set(slot, null);
  emit();
}

export const pillsNow = (): Pills => cur;

const EMPTY: Pills = { action: null, send: null };
export function usePills(): Pills {
  return useSyncExternalStore((f) => { subs.add(f); return () => { subs.delete(f); }; }, () => cur, () => EMPTY);
}
