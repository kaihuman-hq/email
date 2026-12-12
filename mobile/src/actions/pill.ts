// Pill store: one pill at a time (pill-core rules), readable from React with usePill().
import { useSyncExternalStore } from 'react';
import { replaces, type Pill } from './pill-core.ts';

let cur: Pill | null = null;
let seq = 0;
let timer: ReturnType<typeof setTimeout> | undefined;
const subs = new Set<() => void>();
const emit = () => subs.forEach((f) => f());

export type NewPill = Omit<Pill, 'id' | 'from' | 'until'> & { ms?: number; until?: number };

/** Show a pill; returns its id, or null when the rule kept the current one. */
export function showPill(p: NewPill): number | null {
  const now = Date.now();
  const next: Pill = { ...p, id: ++seq, from: now, until: p.until ?? now + (p.ms ?? 4000) };
  if (!replaces(cur, next, now)) return null;
  cur = next;
  if (timer) clearTimeout(timer);
  timer = setTimeout(() => { if (cur?.id === next.id) { cur = null; emit(); } }, Math.max(0, next.until - now));
  emit();
  return next.id;
}

/** Remove the pill (only `id` when given). */
export function hidePill(id?: number) {
  if (!cur || (id !== undefined && cur.id !== id)) return;
  cur = null;
  if (timer) clearTimeout(timer);
  emit();
}

export const pillNow = () => cur;

export function usePill(): Pill | null {
  return useSyncExternalStore((f) => { subs.add(f); return () => { subs.delete(f); }; }, () => cur, () => null);
}
