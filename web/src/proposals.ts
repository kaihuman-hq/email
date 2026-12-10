// Delete proposals (v16 WP-B): "To be deleted" section at the bottom of a list and the
// `/view/proposed` page. Nothing is deleted without a confirm; the server recomputes which
// ids are still proposals, and Undo restores them inside the undo window.
import { toast } from './toast';
import { closeReader, refresh } from './islands/actions';
import { confirmDialog } from './islands/confirm';
import { cursor } from './list';
import { confirmText, keptText, proposedIds } from './proposals-core';

const section = (): HTMLElement | null => document.querySelector<HTMLElement>('#list section.proposed');
const rowsIn = (el: ParentNode): HTMLElement[] => [...el.querySelectorAll<HTMLElement>('.thread-row[data-proposed]')];
const idsIn = (el: ParentNode): string[] => proposedIds(rowsIn(el).map((r) => ({ thrid: r.dataset.thrid, proposed: r.dataset.proposed })));

async function post<T>(url: string, body: Record<string, string>): Promise<T> {
  const r = await fetch(url, { method: 'POST', headers: { 'HX-Request': 'true', Accept: 'application/json' }, body: new URLSearchParams(body) });
  if (!r.ok) throw new Error(String(r.status));
  return (await r.json()) as T;
}

const hide = (els: HTMLElement[]) => { for (const r of els) r.closest('li')?.classList.add('leaving'); };

function undoTrash(ids: number[]): void {
  void Promise.all(ids.map((id) => fetch(`/threads/${id}/untrash`, { method: 'POST', headers: { 'HX-Request': 'true' } }).then((r) => r.status).catch(() => 0)))
    .then((codes) => {
      refresh();
      toast(codes.some((c) => c === 409) ? 'Too late to undo: already in Gmail’s Trash.' : 'Undone');
    });
}

/** "Delete all" (Shift D): every proposed row of the section, after a confirm with the count. */
export async function deleteAllProposed(): Promise<void> {
  const s = section();
  const ids = s ? idsIn(s) : [];
  if (!s || !ids.length) { toast('Nothing proposed for deletion here'); return; }
  const view = s.dataset.view ?? 'all';
  const ok = await confirmDialog(confirmText(ids.length, view), `Delete ${ids.length}`, true);
  if (!ok) return;
  closeReader();
  hide(rowsIn(s));
  let out: { trashed: number[] };
  try {
    out = await post('/proposals/trash', { view, ids: ids.join(',') });
  } catch { toast('That change could not be saved.'); refresh(); return; }
  refresh();
  const n = out.trashed.length;
  toast(n === 1 ? 'Conversation deleted' : `${n} conversations deleted`, () => undoTrash(out.trashed));
}

async function keep(ids: string[], rows: HTMLElement[]): Promise<void> {
  if (!ids.length) return;
  hide(rows);
  try {
    const out = await post<{ kept: number[]; keys: string[] }>('/proposals/keep', { thrid: ids.join(',') });
    toast(keptText(out.kept.length, out.keys));
  } catch { toast('That change could not be saved.'); }
  refresh();
}

/** `y`: keep the cursor row (only a proposed one). */
export function keepCursor(row?: HTMLElement | null): void {
  const r = row ?? cursor();
  if (!r?.dataset.proposed || !r.dataset.thrid) { toast('Keep works on mail proposed for deletion'); return; }
  void keep([r.dataset.thrid], [r]);
}

/** "Keep all" in a section. */
export function keepAllProposed(): void {
  const s = section();
  if (s) void keep(idsIn(s), rowsIn(s));
}

async function forgetKey(btn: HTMLElement): Promise<void> {
  const key = btn.dataset.key;
  if (!key) return;
  try {
    await post('/proposals/forget', { key });
    btn.closest('li')?.remove();
    toast('Forgotten');
  } catch { toast('That change could not be saved.'); }
}

let bound = false;
export function initProposals(): void {
  if (bound) return;
  bound = true;
  document.addEventListener('click', (e) => {
    const act = (e.target as Element).closest<HTMLElement>('[data-act]');
    switch (act?.dataset.act) {
      case 'keep': keepCursor(act.closest<HTMLElement>('.thread-row')); break;
      case 'keep-all-proposed': keepAllProposed(); break;
      case 'delete-proposed': void deleteAllProposed(); break;
      case 'forget-key': void forgetKey(act); break;
    }
  });
}
