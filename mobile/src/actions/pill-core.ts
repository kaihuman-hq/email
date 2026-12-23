// The pills above the dock: two slots (action undo 4 s, send undo 10 s ring; plan section 1).
// Rules for what shows, for how long, and what replaces what.

import type { ActionsOut, Op, SuggestAction, SuggestNow } from '../api/types.ts';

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
  /** Label of the action (Retry runs it again under this label). */
  label?: string;
  /** Row ids hidden by the action (ops' ids + extra hides): put back on undo. */
  hidden?: string[];
  /** A rule the action's result offers ("Always delete from Stripe?"): a second line on the pill. */
  suggest?: SuggestNow;
}

export type PillSlot = 'action' | 'send';
/** The send undo has its own slot; everything else shares the action slot. */
export const slotOf = (k: PillKind): PillSlot => (k === 'sent' ? 'send' : 'action');

export const UNDO_MS = 4000;
export const INFO_MS = 2600;
export const ERROR_MS = 6000;
/** An undo pill that also offers a rule stays longer (two lines to read). */
export const SUGGEST_MS = 9000;

/**
 * Replacement rule, per slot: a new pill replaces only the pill of its own slot (an action never
 * pushes out the send pill, nor the other way round); there the newest wins, except that a quiet
 * `info` pill does not push out an open action Undo: the user may be reaching for it.
 */
export function replaces(cur: Pill | null, next: Pill, now: number): boolean {
  if (cur && slotOf(cur.kind) !== slotOf(next.kind)) return false;
  if (!cur || cur.until <= now) return true;
  if (next.kind !== 'info') return true;
  return cur.kind !== 'undo';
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
  suggest?: SuggestNow;
}

/** Pill for an `/actions` answer: undo of every op that worked; failed ops become Retry. */
export function outcomeOf(label: string, ops: Op[], out: ActionsOut): Outcome {
  const undo: Op[] = [];
  const retry: Op[] = [];
  let suggest: SuggestNow | undefined;
  out.results.forEach((r, i) => {
    if (r.ok) {
      // the server may answer one undo op as an object
      const u = r.undo as Op[] | Op | undefined;
      undo.push(...(Array.isArray(u) ? u : u ? [u] : []));
      suggest ??= r.suggest;
    }
    else if (ops[i]) retry.push(ops[i]!);
  });
  const failed = retry.length;
  if (failed === ops.length && ops.length > 0) return { kind: 'error', text: `Couldn't do that`, retry, failed };
  const text = failed ? `${label} · ${failed} failed` : label;
  if (failed) return { kind: 'error', text, retry, undo, failed };
  const extra = suggest ? { suggest } : {};
  return undo.length ? { kind: 'undo', text, undo, failed, ...extra } : { kind: 'info', text, failed, ...extra };
}

/** ids touched by an op list (rows to hide at once and to put back on undo / failure). */
export function idsOf(ops: Op[]): string[] {
  const s = new Set<string>();
  for (const o of ops) if ('ids' in o) for (const id of o.ids) s.add(id);
  return [...s];
}

/**
 * Row ids to put back after an `/actions` answer with failed ops (`retry`): all failed = every
 * touched id and the whole extra hide set; partly failed = the failed ops' ids, plus the hide set
 * when a `screen` op (whose threads it is) failed.
 */
export function restoreOnFailure(ops: Op[], retry: Op[], hide: string[]): string[] {
  if (!retry.length) return [];
  const all = retry.length === ops.length;
  const back = all ? idsOf(ops) : idsOf(retry);
  if (all || retry.some((o) => o.op === 'screen')) back.push(...hide);
  return [...new Set(back)];
}

/** Button label for a suggestion action; the first one reads "Yes". */
export function suggestLabel(a: SuggestAction, first: boolean): string {
  if (first) return 'Yes';
  switch (a.id) {
    case 'delete': return 'Delete';
    case 'delete_after': return `${a.days ?? 7} days`;
    case 'archive': return 'Skip inbox';
    case 'move': return a.to === 'paper-trail' || (a.to as string) === 'records' ? 'Records' : a.to === 'feed' ? 'Feed' : 'Move';
  }
}

/** Pill text after accepting: "Rule saved · 3 moved". */
export function acceptedText(applied: number): string {
  return applied > 0 ? `Rule saved · applied to ${applied}` : 'Rule saved';
}
