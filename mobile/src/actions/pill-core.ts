// The one pill above the dock: rules for what shows, for how long, and what replaces what.

import type { ActionsOut, Op } from '../api/types.ts';

export type PillKind = 'undo' | 'sent' | 'info' | 'error';
export interface Pill {
  id: number;
  kind: PillKind;
  text: string;
  /** ms epoch when the pill leaves. */
  until: number;
  /** ms epoch when it was shown (the sent ring runs from `from` to `until`). */
  from: number;
  /** Undo ops (posted back unchanged), for `undo`. */
  undo?: Op[];
  /** Retry the failed ops, for `error`. */
  retry?: Op[];
  /** Outbox id to cancel, for `sent`. */
  outbox?: string;
}

export const UNDO_MS = 4000;
export const INFO_MS = 2600;
export const ERROR_MS = 6000;

/**
 * Replacement rule: a new action replaces whatever shows (one pill, newest wins). A quiet `info`
 * pill does not push out a pill that still offers Undo (undo / sent): the user may be reaching for it.
 */
export function replaces(cur: Pill | null, next: Pill, now: number): boolean {
  if (!cur || cur.until <= now) return true;
  if (next.kind !== 'info') return true;
  return cur.kind !== 'undo' && cur.kind !== 'sent';
}

/** Remaining share of a pill's time, 1 -> 0 (the sent pill's ring). */
export function remaining(p: Pill, now: number): number {
  const span = p.until - p.from;
  return span <= 0 ? 0 : Math.max(0, Math.min(1, (p.until - now) / span));
}

/** "Done", "5 done": label for an action over `n` items. */
export function countLabel(verb: string, n: number): string {
  return n > 1 ? `${n} ${verb.toLowerCase()}` : verb;
}

export interface Outcome {
  kind: 'undo' | 'error' | 'info';
  text: string;
  undo?: Op[];
  retry?: Op[];
  failed: number;
}

/** Pill for an `/actions` answer: undo of every op that worked; failed ops become Retry. */
export function outcomeOf(label: string, ops: Op[], out: ActionsOut): Outcome {
  const undo: Op[] = [];
  const retry: Op[] = [];
  out.results.forEach((r, i) => {
    if (r.ok) undo.push(...(r.undo ?? []));
    else if (ops[i]) retry.push(ops[i]!);
  });
  const failed = retry.length;
  if (failed === ops.length && ops.length > 0) return { kind: 'error', text: `Couldn't do that`, retry, failed };
  const text = failed ? `${label} · ${failed} failed` : label;
  if (failed) return { kind: 'error', text, retry, undo, failed };
  return undo.length ? { kind: 'undo', text, undo, failed } : { kind: 'info', text, failed };
}

/** ids touched by an op list (rows to hide at once and to put back on undo / failure). */
export function idsOf(ops: Op[]): string[] {
  const s = new Set<string>();
  for (const o of ops) if ('ids' in o) for (const id of o.ids) s.add(id);
  return [...s];
}
