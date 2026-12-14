// Multi-select in lists (pure): selection order, the spoken count, and the bulk ops of the bar.
import type { Container, Op, Thread, View2 } from '../api/types.ts';

export function toggleSel(sel: string[], id: string): string[] {
  return sel.includes(id) ? sel.filter((x) => x !== id) : [...sel, id];
}

export const announce = (n: number): string => (n === 0 ? 'Selection ended' : `${n} selected`);

const TITLE: Record<Container, string> = {
  screener: 'Screener', 'needs-answer': 'Needs answer', waiting: 'Waiting', feed: 'Feed', 'paper-trail': 'Records', done: 'Done',
};

export type BulkAct = 'done' | 'trash' | { move: Container };
export function bulkOps(act: BulkAct, ids: string[], view: View2): { ops: Op[]; label: string } {
  const n = ids.length;
  if (act === 'done') {
    return view === 'done'
      ? { ops: [{ op: 'move', ids, to: 'needs-answer' }], label: 'Back to Needs answer' }
      : { ops: [{ op: 'done', ids }], label: n > 1 ? `${n} done` : 'Done' };
  }
  if (act === 'trash') return { ops: [{ op: 'trash', ids }], label: n > 1 ? `${n} deleted` : 'Deleted' };
  return { ops: [{ op: 'move', ids, to: act.move }], label: `Moved to ${TITLE[act.move]}` };
}

export function labelLists(threads: Pick<Thread, 'id' | 'labels'>[], ids: string[]): string[][] {
  const by = new Map(threads.map((t) => [t.id, t.labels]));
  return ids.map((id) => by.get(id) ?? []);
}
