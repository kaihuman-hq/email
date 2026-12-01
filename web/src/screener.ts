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
