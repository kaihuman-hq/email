// A fragment request must never be answered with a whole page (the app shell from a static-host
// fallback, a login page): swapped in, it nests a second app inside the first, mounts every island
// again and reloads sidebar and list in a loop. Refuse such a swap.
import { toast } from './toast';

const isDocument = (html: string): boolean => /^\s*(<!doctype|<html[\s>])/i.test(html);

export function initShellGuard(): void {
  document.body.addEventListener('htmx:beforeSwap', (e) => {
    const d = (e as CustomEvent).detail as { xhr?: XMLHttpRequest; target?: Element; shouldSwap: boolean };
    if (!d.target || d.target === document.body || !isDocument(d.xhr?.responseText ?? '')) return;
    d.shouldSwap = false;
    toast('That view could not be loaded.');
  });
}
