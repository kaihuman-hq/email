// Leaving the compose view: after a successful send (or a discard) go back to what was there
// before, the thread being answered or the list. The "Sending… Undo" toast stays; if the send is
// undone the draft comes back as it was.
import { closeReader, openThread } from './islands/actions';
import { toast } from './toast';

interface Detail { elt?: Element; target?: Element; successful?: boolean; xhr?: XMLHttpRequest }

let before = ''; // thread open in the pane when compose replaced it ('' = the list)
let draft: HTMLFormElement | null = null;

const pane = () => document.getElementById('pane');
const back = (): void => (before ? openThread(before) : closeReader());

export function initSent(): void {
  document.body.addEventListener('htmx:beforeSwap', (e) => {
    const d = (e as CustomEvent<Detail>).detail;
    if (d.target?.id !== 'pane' || d.target.querySelector('#compose')) return;
    before = d.target.querySelector<HTMLElement>('article[data-thrid]')?.dataset.thrid ?? '';
  });
  document.body.addEventListener('htmx:afterRequest', (e) => {
    const d = (e as CustomEvent<Detail>).detail;
    const form = d.elt;
    if (!(form instanceof HTMLFormElement) || form.id !== 'compose') return;
    if (!d.successful) return toast(d.xhr?.status === 400 ? 'Check the recipients: the message was not sent.' : 'The message could not be sent.');
    draft = form;
    form.remove();
    back();
  });
  // Esc in the composer discards the form (islands/composer.ts); do not leave an empty pane behind.
  document.addEventListener('keydown', (e) => {
    const form = (e.target as Element | null)?.closest?.('#compose');
    if (e.key === 'Escape' && form && !form.isConnected) back();
  });
  window.addEventListener('outbox-cancelled', () => {
    const p = pane();
    if (!draft || !p) return;
    p.replaceChildren(draft);
    document.getElementById('app')?.classList.add('has-pane');
    document.getElementById('list')?.setAttribute('inert', '');
    draft.querySelector<HTMLTextAreaElement>('textarea[name=body]')?.focus();
    draft = null;
  });
  window.addEventListener('outbox-status', (e) => {
    const s = (e as CustomEvent<{ status?: string }>).detail?.status;
    if (s === 'sent' || s === 'sent_unarchived') draft = null;
  });
}
