// Bulk actions of the selection bar that are not moves: mark read / unread, report spam,
// export. Each applies to the open thread, else the picked rows, the cursor row or a stack
// (same scope as move / delete) and offers an undo that restores exactly what changed.
import { actionScope, closeReader, refresh } from './actions';
import { clearPicks, removeRows } from '../list';
import { toast } from '../toast';

const at = (id: string, what: string) => `/threads/${encodeURIComponent(id)}/${what}`;
const many = (n: number, one: string, more: string) => (n === 1 ? one : more.replace('#', String(n)));

async function postRead(id: string, body: URLSearchParams): Promise<number[]> {
  const r = await fetch(at(id, 'read'), { method: 'POST', headers: { 'HX-Request': 'true', Accept: 'application/json' }, body });
  if (!r.ok) throw new Error(`read ${id}: ${r.status}`);
  return ((await r.json()) as { changed: number[] }).changed;
}

/** Mark read (`Shift+I`) or unread (`Shift+U`). Only threads whose state changes are sent. */
export function markRead(read: boolean, row?: HTMLElement | null): void {
  const scope = actionScope(row);
  if (!scope) return;
  const open = document.querySelector<HTMLElement>('#pane article[data-thrid]');
  // An open thread would mark itself read again on its next refresh.
  if (!read && open) closeReader();
  const rowOf = (id: string) => scope.rows.find((r) => r.dataset.thrid === id);
  const ids = [...new Set(scope.items.map((t) => t.id).filter(Boolean))].filter((id) => {
    const r = rowOf(id);
    return !r || r.classList.contains('unread') === read;
  });
  if (!ids.length) {
    toast(read ? 'Already read' : 'Already unread');
    return;
  }
  for (const id of ids) rowOf(id)?.classList.toggle('unread', !read);
  const sent = Promise.all(ids.map((id) => postRead(id, new URLSearchParams({ value: String(read) }))));
  sent.then(refresh, () => { toast('That change could not be saved.'); refresh(); });
  const n = ids.length;
  toast(read ? many(n, 'Marked read', '# conversations marked read') : many(n, 'Marked unread', '# conversations marked unread'), () => {
    // Undo: a mark read gives back exactly the messages it changed; a mark unread (only
    // threads that were fully read) is undone by marking them read again.
    void sent.then((changed) => Promise.all(ids.map((id, i) => {
      const body = new URLSearchParams({ value: String(!read) });
      if (read) {
        if (!changed[i]?.length) return [];
        changed[i]!.forEach((u) => body.append('uid', String(u)));
      }
      return postRead(id, body);
    }))).then(refresh, refresh);
    toast(read ? 'Mark read undone' : 'Mark unread undone');
  });
}

/** Report spam (`!`): hidden now, moved to Gmail's Spam after the undo window. */
export function reportSpam(row?: HTMLElement | null): void {
  const scope = actionScope(row);
  const ids = [...new Set(scope?.items.map((t) => t.id).filter(Boolean) ?? [])];
  if (!scope || !ids.length) return;
  closeReader();
  removeRows(scope.rows.filter((r) => ids.includes(r.dataset.thrid ?? '')));
  clearPicks();
  const post = (id: string, what: string) => fetch(at(id, what), { method: 'POST', headers: { 'HX-Request': 'true' } })
    .then((r) => r.status).catch(() => 0);
  const sent = Promise.all(ids.map((id) => post(id, 'spam')));
  void sent.then((codes) => {
    if (codes.some((c) => c < 200 || c >= 300)) toast('That change could not be saved.');
    refresh();
  });
  const n = ids.length;
  toast(many(n, 'Reported as spam', '# conversations reported as spam'), () => {
    // After the reports themselves (`post` never rejects): an untrash landing first would
    // be undone by them.
    void sent.then(() => Promise.all(ids.map((id) => post(id, 'untrash')))).then((codes) => {
      refresh();
      if (codes.some((c) => c === 409)) toast('Too late to undo: already in Gmail’s Spam.');
      else if (codes.some((c) => c < 200 || c >= 300)) toast('That change could not be saved.');
    });
    toast(many(n, 'Spam report undone', '# spam reports undone'));
  });
}

/** Export: hand the thread ids to whoever listens for `bulk-export` (export lives elsewhere). */
export function exportSelected(row?: HTMLElement | null): void {
  const ids = [...new Set(actionScope(row)?.items.map((t) => t.id).filter(Boolean) ?? [])];
  if (!ids.length) return;
  window.dispatchEvent(new CustomEvent('bulk-export', { detail: { ids } }));
}

/** Export to a GitHub repository: same scope, handled by the dialog in `github-export.ts`. */
export function exportSelectedToGithub(row?: HTMLElement | null): void {
  const ids = [...new Set(actionScope(row)?.items.map((t) => t.id).filter(Boolean) ?? [])];
  if (!ids.length) return;
  window.dispatchEvent(new CustomEvent('bulk-export-github', { detail: { ids } }));
}
