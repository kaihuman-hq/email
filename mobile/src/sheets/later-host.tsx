// One Later sheet for the whole app: a swipe left, the thread's Later button and the Today card
// call `openLater(item)`; the host (mounted once in the root layout) runs the chosen op.
import { useSyncExternalStore } from 'react';
import type { Thread } from '../api/types';
import { runOps } from '../actions/run';
import { formatFuture } from '../when-core.ts';
import { Later } from './Later';

let cur: Thread | null = null;
const subs = new Set<() => void>();
const emit = () => subs.forEach((f) => f());
const read = () => cur;
const sub = (f: () => void) => { subs.add(f); return () => { subs.delete(f); }; };

export function openLater(t: Thread) { cur = t; emit(); }
function close() { cur = null; emit(); }

export function LaterHost() {
  const t = useSyncExternalStore(sub, read, read);
  const go = (ops: Parameters<typeof runOps>[0], label: string) => { close(); void runOps(ops, label); };
  return (
    <Later
      open={!!t}
      onClose={close}
      onPick={(until) => t && go([{ op: 'snooze', ids: [t.id], until }], `Until ${formatFuture(new Date(until * 1000), new Date())}`)}
      onTodo={() => t && go([{ op: 'todo', ids: [t.id], on: true, prev: t.container }], 'To do')}
      onAside={() => t && go([{ op: 'aside', ids: [t.id], on: true }], 'Set aside')}
    />
  );
}
