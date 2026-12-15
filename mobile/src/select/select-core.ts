// Multi-select in lists (pure): selection order, the spoken count, and the bulk ops of the bar.
import type { Container, Op, Thread, View2 } from '../api/types.ts';

export function toggleSel(sel: string[], id: string): string[] {
  return sel.includes(id) ? sel.filter((x) => x !== id) : [...sel, id];
}

/** Selection state. Rule: `on` stays until Cancel / Esc / an action, also when the last pick is removed. */
export interface SelState { on: boolean; ids: string[] }
export const selOff: SelState = { on: false, ids: [] };
export const selEnter = (s: SelState): SelState => (s.on ? s : { on: true, ids: [] });
export const selToggle = (s: SelState, id: string): SelState => ({ on: true, ids: toggleSel(s.ids, id) });
export const stackSelected = (ids: string[], sel: string[]): boolean => ids.length > 0 && ids.every((i) => sel.includes(i));
export function selToggleMany(s: SelState, ids: string[]): SelState {
  const out = stackSelected(ids, s.ids) ? s.ids.filter((i) => !ids.includes(i)) : [...s.ids, ...ids.filter((i) => !s.ids.includes(i))];
  return { on: true, ids: out };
}
export const selAll = (ids: string[]): SelState => ({ on: true, ids: [...new Set(ids)] });
export const selNone = (s: SelState): SelState => ({ on: s.on, ids: [] });
export const selEnd = (): SelState => selOff;

export type BarKey = 'delete' | 'done' | 'move' | 'label' | 'more';
/** Which bar actions apply per view: trash cannot delete again, spam / trash have no move / label. */
export function barActs(view: View2): BarKey[] {
  if (view === 'trash') return ['done', 'more'];
  if (view === 'spam') return ['delete', 'done', 'more'];
  if (view === 'sent') return ['delete', 'more'];
  return ['delete', 'done', 'move', 'label', 'more'];
}

export const announce = (n: number): string => (n === 0 ? 'Selection ended' : `${n} selected`);

const TITLE: Record<Container, string> = {
  screener: 'Screener', 'needs-answer': 'Needs answer', waiting: 'Waiting', feed: 'Feed', 'paper-trail': 'Records', done: 'Done',
};

export type BulkAct = 'done' | 'trash' | { move: Container };
export function bulkOps(act: BulkAct, ids: string[], view: View2): { ops: Op[]; label: string } {
  const n = ids.length;
  if (act === 'done' && view === 'trash') return { ops: [{ op: 'untrash', ids }], label: 'Restored' };
  if (act === 'done' && view === 'spam') return { ops: [{ op: 'not_spam', ids }], label: 'Not spam' };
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
