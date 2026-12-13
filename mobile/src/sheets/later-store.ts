// One Later sheet for the whole app. A row (or the reader) asks with askLater(item); the mounted
// <LaterHost/> shows the sheet; the answer is the ops to run (the caller runs them, so its own
// refresh logic applies) or null when the sheet was closed. SwipeRow reads useLaterState(key) to
// stay parked while its sheet is open and to leave once a choice was made.
import { useSyncExternalStore } from 'react';
import type { Item, Op } from '../api/types';

export type LaterState = 'idle' | 'open' | 'picked';
export interface LaterAnswer { ops: Op[]; label: string }
interface Ask { key: string; ids: string[]; resolve: (a: LaterAnswer | null) => void }

let ask: Ask | null = null;
let picked: string | null = null;
let hosts = 0;
const subs = new Set<() => void>();
const emit = () => subs.forEach((f) => f());
const sub = (f: () => void) => { subs.add(f); return () => { subs.delete(f); }; };

export const itemKey = (item: Item): string => (item.t === 'thread' ? `t:${item.id}` : `s:${item.key}`);

/** True while a LaterHost is mounted (otherwise callers fall back to their own default). */
export const laterHosted = () => hosts > 0;
export function hostMounted(): () => void { hosts += 1; emit(); return () => { hosts -= 1; emit(); }; }

/**
 * Open the sheet for an item; resolves with the chosen ops or null. A second ask closes the first.
 * Stacks have no Later (no thread ids): resolves null at once and opens nothing.
 */
export function askLater(item: Item): Promise<LaterAnswer | null> {
  const ids = item.t === 'thread' ? [item.id] : [];
  if (!ids.length) return Promise.resolve(null);
  if (ask) answer(null);
  return new Promise((resolve) => { ask = { key: itemKey(item), ids, resolve }; picked = null; emit(); });
}

/** The host answers (null = closed without a choice). */
export function answer(a: LaterAnswer | null) {
  if (!ask) return;
  const cur = ask;
  ask = null;
  picked = a ? cur.key : null;
  emit();
  cur.resolve(a);
}

export const currentAsk = () => ask;
export function useCurrentAsk(): Ask | null { return useSyncExternalStore(sub, () => ask, () => null); }

/** Sheet state for one item key, read now. */
export const laterStateOf = (key: string): LaterState => (ask?.key === key ? 'open' : picked === key ? 'picked' : 'idle');
export function useLaterState(key: string): LaterState {
  return useSyncExternalStore(sub, () => laterStateOf(key), () => 'idle');
}
export function useLaterHosted(): boolean { return useSyncExternalStore(sub, laterHosted, () => false); }
