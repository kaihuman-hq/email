// Clear: the queue of one session. Screener senders first (as deck cards), then needs-you threads,
// then Needs answer. Stacks are not in the queue (bulk mail; the list's stack swipe handles them).

import type { Item, Sender, Thread, Home } from '../api/types.ts';

export type Entry = { kind: 'sender'; key: string; sender: Sender } | { kind: 'thread'; key: string; thread: Thread };

const threadsOf = (items: Item[]): Thread[] => items.filter((i): i is Thread => i.t === 'thread');

/** Build the queue; a thread shows once (first place wins); `skip` = keys already handled this session. */
export function buildQueue(senders: Sender[], home: Pick<Home, 'sections'>, needsAnswer: Item[], skip: Set<string> = new Set()): Entry[] {
  const out: Entry[] = [];
  const seen = new Set<string>(skip);
  for (const s of senders) {
    const key = `s:${s.addr}`;
    if (seen.has(key)) continue;
    seen.add(key);
    // a sender's threads are decided with the sender
    for (const id of s.thread_ids) seen.add(`t:${id}`);
    out.push({ kind: 'sender', key, sender: s });
  }
  const needsYou = home.sections.find((s) => s.key === 'needs-you')?.items ?? [];
  for (const t of [...threadsOf(needsYou), ...threadsOf(needsAnswer)]) {
    const key = `t:${t.id}`;
    if (seen.has(key)) continue;
    seen.add(key);
    out.push({ kind: 'thread', key, thread: t });
  }
  return out;
}

/** Ring share: handled / (handled + left). 0 when nothing at all. */
export function share(handled: number, left: number): number {
  const all = handled + left;
  return all === 0 ? 0 : handled / all;
}

/** "5 left", "1 left", "Last one". */
export function leftLabel(left: number): string {
  if (left <= 0) return 'All clear';
  return left === 1 ? 'Last one' : `${left} left`;
}

/** How a session ends: the Zero screen once a day when nothing is open, else a quiet pill. */
export function ending(left: number, open: number, zeroShownToday: boolean): 'zero' | 'pill' | 'continue' {
  if (left > 0) return 'continue';
  return open === 0 && !zeroShownToday ? 'zero' : 'pill';
}

/** What the header ring / rail draw: the handled share, with a small start mark so a fresh
 *  session reads as progress (an empty circle looked like a spinner). */
export const START_MARK = 0.04;
export function shown(handled: number, left: number): number {
  const all = handled + left;
  if (all === 0) return 0;
  return Math.max(START_MARK, handled / all);
}
