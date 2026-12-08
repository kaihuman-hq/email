// Screener decisions: the decided rows leave at once; the list is then reconciled with the
// server (other rows the new rule covers leave too; on an error the rows come back).
import htmx from 'htmx.org';
import { removeRows } from './list';
import { toast } from './toast';

interface Detail { elt?: Element; successful?: boolean; pathInfo?: { requestPath?: string } }

export function initScreener(): void {
  document.body.addEventListener('htmx:beforeRequest', (e) => {
    const form = (e as CustomEvent<Detail>).detail.elt?.closest?.('#list form.decide');
    if (!form) return;
    const items = form.id === 'screener-bulk'
      ? [...document.querySelectorAll<HTMLElement>('#list input.pick:checked')].map((i) => i.closest('li'))
      : [form.closest('li')];
    removeRows(items.map((li) => li?.querySelector<HTMLElement>('.thread-row')).filter((r): r is HTMLElement => !!r));
  });
  document.body.addEventListener('htmx:afterRequest', (e) => {
    const d = (e as CustomEvent<Detail>).detail;
    if (d.pathInfo?.requestPath !== '/screener/decide') return;
    if (!d.successful) toast('That decision could not be saved.');
    htmx.trigger(document.body, 'list-stale');
  });
}

/** True while the Screener list is shown (and no thread is open). */
export const inScreener = (): boolean =>
  !!document.querySelector('#list #threads.screener') && !document.getElementById('app')?.classList.contains('has-pane');

/** `y` / `b` (v21 D1): submit the cursor row's decide form (or the bulk form over picked rows) with
 * the row's selected target; the same request as the Allow / Block buttons. */
export function decide(action: 'allow' | 'block'): boolean {
  if (!inScreener()) return false;
  const picked = document.querySelector('#list input.pick:checked');
  const form = picked
    ? document.getElementById('screener-bulk')
    : document.querySelector<HTMLElement>('#list .thread-row.selected')?.closest('li')?.querySelector('form.decide');
  const btn = form?.querySelector<HTMLButtonElement>(`button[name=action][value=${action}]`);
  if (!btn) return false;
  btn.click();
  return true;
}
