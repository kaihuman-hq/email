// v20 WP-C: prefetch thread fragments (`?prefetch=1`, does not mark read) 120 ms after the cursor
// rests (itself, previous and next thread row; not stacks) and after a 150 ms row hover.
import { threads } from './thread-cache.ts';
import { neighbours, type Item } from './advance-core.ts';
import { cursor, isHead, rows, stackOf } from './list';

const inflight = new Map<string, number>();
let gen = 0;
const saveData = (): boolean => !!(navigator as Navigator & { connection?: { saveData?: boolean } }).connection?.saveData;
const openId = (): string | undefined => document.querySelector<HTMLElement>('#pane article[data-thrid]')?.dataset.thrid;

export const itemOf = (r: HTMLElement): Item => ({ id: isHead(r) ? `stack:${stackOf(r)?.dataset.stack ?? ''}` : (r.dataset.thrid ?? ''), head: isHead(r) || !r.dataset.thrid });
export const listItems = (): Item[] => rows().map(itemOf);

export async function prefetch(id: string): Promise<void> {
  if (!id || saveData() || threads.has(id) || inflight.has(id) || id === openId()) return;
  const g = ++gen;
  inflight.set(id, g);
  try {
    const r = await fetch(`/threads/${encodeURIComponent(id)}?prefetch=1`, { headers: { 'HX-Request': 'true' } });
    const html = r.ok ? await r.text() : '';
    // Dropped meanwhile (SSE event, own action): the copy may be stale.
    if (html && inflight.get(id) === g) threads.put(id, html);
  } catch { /* offline: the open falls back to a normal request */ } finally {
    if (inflight.get(id) === g) inflight.delete(id);
  }
}

/** Forget a thread's copy (and any answer still on its way). */
export function dropThread(id: string): void {
  threads.drop(id);
  inflight.delete(id);
}

export function initPrefetch(): void {
  let rest: ReturnType<typeof setTimeout> | undefined;
  document.addEventListener('cursor-change', () => {
    clearTimeout(rest);
    rest = setTimeout(() => {
      const c = cursor();
      if (!c) return;
      for (const id of neighbours(listItems(), itemOf(c).id)) void prefetch(id);
    }, 120);
  });
  let hover: ReturnType<typeof setTimeout> | undefined;
  document.addEventListener('pointerover', (e) => {
    const row = (e.target as Element).closest?.<HTMLElement>('#list .thread-row');
    clearTimeout(hover);
    if (!row || isHead(row) || !row.dataset.thrid) return;
    const id = row.dataset.thrid;
    hover = setTimeout(() => void prefetch(id), 150);
  }, { passive: true });
}
