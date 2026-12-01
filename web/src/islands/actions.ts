import htmx from 'htmx.org';
import { clearPicks, cursor, isHead, removeRows, targets, type Target } from '../list';
import { runUndo, toast } from '../toast';

const NAMES: Record<string, string> = {
  screener: 'Screener',
  'needs-answer': 'Needs answer',
  waiting: 'Waiting',
  feed: 'Feed',
  'paper-trail': 'Paper trail',
  done: 'Done',
};
const app = () => document.getElementById('app');
const openArticle = () => document.querySelector<HTMLElement>('#pane article[data-thrid]');

export interface Current { id: string; row: HTMLElement | null }

/** Current single thread: the open reader article, else the cursor row. */
export function currentThread(): Current | null {
  const art = openArticle();
  if (art?.dataset.thrid) return { id: art.dataset.thrid, row: null };
  const row = cursor();
  if (row?.dataset.thrid) return { id: row.dataset.thrid, row };
  return null;
}

export function closeReader(): void {
  const a = app();
  if (!a?.classList.contains('has-pane')) return;
  a.classList.remove('has-pane');
  document.getElementById('list')?.removeAttribute('inert');
  const pane = document.getElementById('pane');
  if (pane) pane.innerHTML = '';
}

export function openThread(id: string): void {
  void htmx.ajax('get', `/threads/${encodeURIComponent(id)}`, '#pane');
}

const post = (id: string, container: string) =>
  htmx.ajax('post', `/threads/${encodeURIComponent(id)}/container`, { target: '#toast-root', swap: 'none', values: { container } });
const refresh = () => htmx.trigger(document.body, 'list-stale');
const count = (n: number) => (n === 1 ? 'Conversation' : `${n} conversations`);

/** Move the open thread, the picked rows, the cursor row or a whole stack; offers undo. */
export function moveTo(container: string, row?: HTMLElement | null): void {
  const art = row ? null : openArticle();
  // Compose or rules cover the list: single keys must not act on the hidden cursor row.
  if (!row && !art && app()?.classList.contains('has-pane')) return;
  let items: Target[];
  let rs: HTMLElement[] = [];
  if (art?.dataset.thrid) {
    items = [{ id: art.dataset.thrid, from: art.dataset.container ?? '' }];
    const r = document.querySelector<HTMLElement>(`#list .thread-row[data-thrid="${CSS.escape(art.dataset.thrid)}"]`);
    if (r) rs = [r];
  } else {
    ({ items, rows: rs } = targets(row));
  }
  items = items.filter((t) => t.id && t.from !== container);
  if (!items.length) return;
  closeReader();
  removeRows(rs.filter((r) => items.some((t) => t.id === r.dataset.thrid)));
  clearPicks();
  void Promise.all(items.map((t) => post(t.id, container))).then(refresh, refresh);
  const msg = `${count(items.length)} moved to ${NAMES[container] ?? container}`;
  if (items.some((t) => !t.from)) return toast(msg); // origin unknown: no undo to offer
  toast(msg, () => {
    void Promise.all(items.map((t) => post(t.id, t.from))).then(refresh, refresh);
    toast(items.length === 1 ? 'Move undone' : `${items.length} moves undone`);
  });
}

export const archive = (row?: HTMLElement | null): void => moveTo('done', row);
export const waiting = (row?: HTMLElement | null): void => moveTo('waiting', row);
export const undo = (): void => void runUndo();

export function kaihuman(): void {
  const c = currentThread();
  if (!c) return;
  const id = encodeURIComponent(c.id);
  // Badge host exists only when the thread is open; else promote without a swap.
  const open = !c.row && document.getElementById('kaihuman-badge');
  void htmx
    .ajax('post', `/threads/${id}/kaihuman`, open ? { target: '#kaihuman-badge', swap: 'innerHTML' } : { target: '#toast-root', swap: 'none' })
    .then(() => (open ? undefined : toast('Sent to kaihuman')));
}

export function reply(): void {
  const c = currentThread();
  if (c) void htmx.ajax('get', `/compose?thread=${encodeURIComponent(c.id)}`, '#pane');
}

export const compose = (): void => void htmx.ajax('get', '/compose', '#pane');
export const sendersRules = (): void => void htmx.ajax('get', '/rules', '#pane');
export const openCursor = (): void => {
  const c = cursor();
  if (c && !isHead(c) && c.dataset.thrid) openThread(c.dataset.thrid);
};
