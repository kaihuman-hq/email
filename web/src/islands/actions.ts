import htmx from 'htmx.org';

export interface Current { id: string; row: HTMLElement | null }

/** Current thread: the open pane article, else the selected list row. */
export function currentThread(): Current | null {
  const art = document.querySelector<HTMLElement>('#pane article[data-thrid]');
  if (art?.dataset.thrid) return { id: art.dataset.thrid, row: null };
  const row = document.querySelector<HTMLElement>('#list .thread-row.selected');
  if (row?.dataset.thrid) return { id: row.dataset.thrid, row };
  return null;
}

/** Move selection to the next row (or previous when last) after a row was acted on. */
function advance(row: HTMLElement): void {
  const rows = [...document.querySelectorAll<HTMLElement>('#list .thread-row')];
  const i = rows.indexOf(row);
  const n = rows[i + 1] ?? rows[i - 1];
  if (!n) return;
  rows.forEach((x) => x.classList.remove('selected'));
  n.classList.add('selected');
  n.scrollIntoView({ block: 'nearest' });
}

export function moveTo(container: string): void {
  const c = currentThread();
  if (!c) return;
  void htmx.ajax('post', `/threads/${encodeURIComponent(c.id)}/container`, {
    target: '#pane',
    values: { container },
  });
  if (c.row) advance(c.row);
}

export const archive = (): void => moveTo('done');
export const waiting = (): void => moveTo('waiting');

export function kaihuman(): void {
  const c = currentThread();
  if (!c) return;
  const id = encodeURIComponent(c.id);
  // Badge host exists only when the thread is open; else promote without a swap.
  const open = !c.row && document.getElementById('kaihuman-badge');
  void htmx
    .ajax('post', `/threads/${id}/kaihuman`, open
      ? { target: '#kaihuman-badge', swap: 'innerHTML' }
      : { target: '#pane', swap: 'none' })
    .then(() => htmx.ajax('get', `/threads/${id}`, '#pane'));
}

export function reply(): void {
  const c = currentThread();
  if (c) void htmx.ajax('get', `/compose?thread=${encodeURIComponent(c.id)}`, '#pane');
}

export const sendersRules = (): void => void htmx.ajax('get', '/rules', '#pane');
