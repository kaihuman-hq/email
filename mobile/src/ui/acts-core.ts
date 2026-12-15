// Pure rules for the Done / Later actions (no React Native imports).
import type { Item, Op, View } from '../api/types.ts';

/**
 * Done. Only in the Done view itself does "done" mean back to Needs answer. In To do the server
 * treats `done` as completing the to-do. A stack is Done for all, from its own container.
 */
export function doneOps(item: Item, view: View): Op[] {
  if (item.t === 'stack') return [{ op: 'stack_done', key: item.key, from: item.newest.container }];
  if (view === 'done') return [{ op: 'move', ids: [item.id], to: 'needs-answer' }];
  return [{ op: 'done', ids: [item.id] }];
}

/** Later needs real thread ids; a stack row has only its newest one, so it is not offered. */
export const canLater = (item: Item): boolean => item.t === 'thread';

/** An action went through only when the answer exists and every op was accepted. */
export function allOk(out: { results: { ok: boolean }[] } | null | undefined): boolean {
  return !!out && out.results.length > 0 && out.results.every((r) => r.ok);
}

/** Delete: a thread to Trash; a stack deletes all its threads from its own container. */
export function trashOps(item: Item): Op[] {
  if (item.t === 'stack') return [{ op: 'stack_trash', key: item.key, from: item.newest.container }];
  return [{ op: 'trash', ids: [item.id] }];
}
