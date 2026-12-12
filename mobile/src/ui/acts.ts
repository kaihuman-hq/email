// Thread actions used by rows and the reader. They go through runOps (WP-M2 adds pill + haptics).
import type { Item, Op, Thread } from '../api/types';
import { runOps } from '../actions/run';
import { refreshAfterActions } from '../data/queries';

async function run(ops: Op[], label: string) {
  try {
    const out = await runOps(ops, label);
    refreshAfterActions(out);
    return out;
  } catch {
    return null;
  }
}

/** Done; in Done itself "done" means back to Needs answer. Stacks: Done for all. */
export function doneOps(item: Item): Op[] {
  if (item.t === 'stack') return [{ op: 'stack_done', key: item.key, from: item.newest.container }];
  if (item.container === 'done') return [{ op: 'move', ids: [item.id], to: 'needs-answer' }];
  return [{ op: 'done', ids: [item.id] }];
}

export function done(item: Item) {
  const n = item.t === 'stack' ? item.n : 1;
  return run(doneOps(item), n > 1 ? `${n} done` : 'Done');
}

/** Later without a sheet (WP-M2 brings the Later sheet): tomorrow 8:00 local. */
export function tomorrowMorning(now = new Date()): number {
  const d = new Date(now);
  d.setDate(d.getDate() + 1);
  d.setHours(8, 0, 0, 0);
  return Math.floor(d.getTime() / 1000);
}

export function later(item: Item) {
  const ids = item.t === 'stack' ? [item.newest.id] : [item.id];
  return run([{ op: 'snooze', ids, until: tomorrowMorning() }], 'Until tomorrow');
}

export function act(ops: Op[], label: string) {
  return run(ops, label);
}

export type { Thread };
