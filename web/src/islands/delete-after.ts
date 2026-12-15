// "Delete in…": schedule conversations for deletion (Done + labels `To be deleted` and
// `Delete/YYYY-MM-DD`; the server deletes them when the day comes). Applies to the open thread,
// picked rows, the cursor row or a stack (same scope as move / delete); undo cancels the schedule
// and puts each thread back where it was. Chunk: loaded through `delete-after-lazy.ts`.
import { actionScope, closeReader, refresh, settle } from './actions';
import { clearPicks, removeRows } from '../list';
import { toast } from '../toast';
import { MAX_DAYS, MIN_DAYS, PRESETS, formFor, parseDays, toastText, undoPlan, type Scheduled } from '../delete-after-core';

type Row = HTMLElement | null | undefined;
const json = { 'HX-Request': 'true', Accept: 'application/json' };

const idsOf = (scope: { items: { id: string }[] }): string[] => [...new Set(scope.items.map((t) => t.id).filter(Boolean))];

/** Ask for a number of days: preset buttons plus a custom field. Resolves to days, or null on cancel. */
export function askDays(): Promise<number | null> {
  return new Promise((resolve) => {
    const dlg = document.createElement('dialog');
    dlg.className = 'confirm-all delete-in';
    dlg.setAttribute('aria-label', 'Delete in');
    const p = document.createElement('p');
    p.textContent = 'Delete these conversations in…';
    const end = (v: number | null) => { dlg.close(); dlg.remove(); resolve(v); };
    const presets = document.createElement('div');
    presets.className = 'confirm-foot';
    for (const x of PRESETS) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'btn';
      b.textContent = x.label;
      b.onclick = () => end(x.days);
      presets.append(b);
    }
    const form = document.createElement('form');
    form.className = 'confirm-foot';
    const input = document.createElement('input');
    input.className = 'input';
    input.placeholder = 'e.g. 45, 3w, 2m';
    input.setAttribute('aria-label', `Days (${MIN_DAYS} to ${MAX_DAYS}), or 3w / 2m / 1y`);
    const go = document.createElement('button');
    go.type = 'submit';
    go.className = 'btn btn-primary btn-danger';
    go.textContent = 'Schedule';
    const err = document.createElement('p');
    err.className = 'error';
    err.hidden = true;
    form.append(input, go);
    form.onsubmit = (e) => {
      e.preventDefault();
      const d = parseDays(input.value);
      if (d) return end(d);
      err.textContent = `Enter ${MIN_DAYS} to ${MAX_DAYS} days, e.g. 45, 3w or 2m.`;
      err.hidden = false;
    };
    dlg.append(p, presets, form, err);
    dlg.addEventListener('cancel', (e) => { e.preventDefault(); end(null); });
    document.body.append(dlg);
    dlg.showModal();
    input.focus();
  });
}

async function post(url: string, body: URLSearchParams): Promise<unknown> {
  const r = await fetch(url, { method: 'POST', headers: json, body });
  if (!r.ok) throw new Error(`${url}: ${r.status}`);
  return r.json();
}
const at = (id: string) => `/threads/${encodeURIComponent(id)}/delete-after`;

async function schedule(ids: string[], days: number): Promise<Scheduled> {
  if (ids.length > 1) {
    const d = (await post('/threads/delete-after', formFor({ ids, days }))) as Scheduled;
    return d;
  }
  const d = (await post(at(ids[0]!), formFor({ days }))) as { prev: string; date: string };
  return { threads: 1, prev: { [ids[0]!]: d.prev }, date: d.date };
}

const cancelAll = (plan: { id: string; restore: string }[]): Promise<unknown> =>
  Promise.allSettled(plan.map((p) => post(at(p.id), formFor({ cancel: true, restore: p.restore }))));

/** Schedule the target conversations for deletion in `days` days; `days` omitted = ask. */
export async function deleteIn(days?: number, row?: Row): Promise<void> {
  const scope = actionScope(row);
  const ids = scope ? idsOf(scope) : [];
  if (!scope || !ids.length) return;
  const d = days ?? (await askDays());
  if (!d) return;
  closeReader();
  // In Done the rows stay (they only gain the chip on the refresh).
  if (document.querySelector('#list #threads')?.getAttribute('data-container') !== 'done') {
    removeRows(scope.rows.filter((r) => ids.includes(r.dataset.thrid ?? '')));
  }
  clearPicks();
  let out: Scheduled;
  try { out = await schedule(ids, d); } catch { toast('That change could not be saved.'); refresh(); return; }
  settle();
  toast(toastText(out.threads ?? ids.length, d), () => {
    void cancelAll(undoPlan(out.prev)).then(refresh);
    toast('Schedule cancelled');
  });
}

/** Targets that carry a schedule (`data-delete-on`): the open thread, else rows in scope. */
export function scheduledIds(row?: Row): string[] {
  const art = row ? null : document.querySelector<HTMLElement>('#pane article[data-thrid]');
  if (art) return art.dataset.deleteOn && art.dataset.thrid ? [art.dataset.thrid] : [];
  const scope = actionScope(row);
  return [...new Set((scope?.rows ?? []).filter((r) => r.dataset.deleteOn || r.querySelector('[data-delete-on]')).map((r) => r.dataset.thrid ?? '').filter(Boolean))];
}

/** Remove the schedule (labels) from the target conversations; they stay in Done. */
export async function cancelDelete(row?: Row): Promise<void> {
  const ids = scheduledIds(row);
  if (!ids.length) return void toast('Nothing scheduled to delete');
  const res = await Promise.allSettled(ids.map((id) => post(at(id), formFor({ cancel: true }))));
  refresh();
  toast(res.some((r) => r.status === 'rejected') ? 'That change could not be saved.' : ids.length === 1 ? 'Scheduled delete cancelled' : `${ids.length} scheduled deletes cancelled`);
}
