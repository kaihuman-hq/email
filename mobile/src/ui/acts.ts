// Thread actions used by rows and the reader. They go through runOps (WP-M2 adds pill + haptics).
import type { Item, Op, Thread, View } from '../api/types';
import { askLater, laterHosted } from '../sheets/later-store';
import { canLater, doneOps, trashOps } from './acts-core';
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

export function done(item: Item, view: View) {
  const n = item.t === 'stack' ? item.n : 1;
  return run(doneOps(item, view), n > 1 ? `${n} done` : 'Done');
}

export function trash(item: Item) {
  return run(trashOps(item), item.t === 'stack' ? `${item.n} deleted` : 'Deleted');
}

/** Later without a sheet (WP-M2 brings the Later sheet): tomorrow 8:00 local. */
export function tomorrowMorning(now = new Date()): number {
  const d = new Date(now);
  d.setDate(d.getDate() + 1);
  d.setHours(8, 0, 0, 0);
  return Math.floor(d.getTime() / 1000);
}

/** Later: the shared sheet when a LaterHost is mounted, else tomorrow 8:00. Stacks have no Later. */
export async function later(item: Item) {
  if (!canLater(item) || item.t !== 'thread') return null;
  if (laterHosted()) {
    const a = await askLater(item);
    return a ? run(a.ops, a.label) : null;
  }
  return run([{ op: 'snooze', ids: [item.id], until: tomorrowMorning() }], 'Until tomorrow');
}

export function act(ops: Op[], label: string) {
  return run(ops, label);
}

export type { Thread };
