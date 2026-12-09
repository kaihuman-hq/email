// Leaving the compose view: after a successful send (or a discard) go back to what was there
// before, the thread being answered or the list. The "Sending… Undo" toast stays; if the send is
// undone the draft comes back as it was.
import { closeReader, openRow, openThread, pref, refresh, showSlot } from './islands/actions';
import { advanceTarget } from './advance-core';
import { listItems } from './prefetch';
import { removeRows, setCursor } from './list';
import { toast } from './toast';
import { SentFiles, parseMeta, type Att } from './attach-core';
import { afterSend, restorePlace } from './reply-slot-core';
import './v22-b.css';

interface Detail { elt?: Element; target?: Element; successful?: boolean; xhr?: XMLHttpRequest }

let before = ''; // thread open in the pane when compose replaced it ('' = the list)
const drafts = new Map<string, HTMLFormElement>(); // outbox id → form of a send that can still be undone

const files = new SentFiles(); // outbox id → files the form listed when it was sent
const snap = new WeakMap<Element, Att[]>();
const restoreFiles = (form: Element, id: string): void => {
  const list = files.take(id);
  if (!list.length) return;
  // The attachments island is a lazy chunk: a form it has not mounted on yet reads the list from
  // `data-draft-atts` when it does; a mounted one takes the event.
  (form as HTMLElement).dataset.draftAtts = JSON.stringify(list);
  form.dispatchEvent(new CustomEvent('draft-atts', { detail: list }));
};

const pane = () => document.getElementById('pane');
const back = (): void => (before ? openThread(before) : closeReader());

const rowOf = (id: string) => document.querySelector<HTMLElement>(`#list .thread-row[data-thrid="${CSS.escape(id)}"]`);

/** Send and Done / Waiting (v21 D1): the answered thread left its list, so its row goes and the
 * advance rule (`pref:advance`) opens the next one instead of reopening the thread. */
function advanceFrom(id: string, to: string): void {
  const next = advanceTarget(listItems(), id, pref('advance'));
  const row = rowOf(id);
  closeReader();
  const from = row?.dataset.container ?? row?.closest<HTMLElement>('[data-container]')?.dataset.container;
  if (row && from !== to) removeRows([row]);
  const n = next ? rowOf(next) : null;
  if (n) { setCursor(n); openRow(n); }
}

export function initSent(): void {
  document.body.addEventListener('htmx:beforeSwap', (e) => {
    const d = (e as CustomEvent<Detail>).detail;
    if (d.target?.id !== 'pane' || d.target.querySelector(':scope > #compose')) return; // an inline form keeps the thread
    before = d.target.querySelector<HTMLElement>('article[data-thrid]')?.dataset.thrid ?? '';
  });
  // Capture phase: runs before the form's own listener in islands/attachments.ts clears its chips.
  document.body.addEventListener('htmx:afterRequest', (e) => {
    const f = (e as CustomEvent<Detail>).detail.elt;
    if (f instanceof HTMLFormElement && f.id === 'compose') snap.set(f, parseMeta(f.querySelector<HTMLInputElement>('input[name=atts]')?.dataset.meta));
  }, true);
  document.body.addEventListener('htmx:afterRequest', (e) => {
    const d = (e as CustomEvent<Detail>).detail;
    const form = d.elt;
    if (!(form instanceof HTMLFormElement) || form.id !== 'compose') return;
    if (!d.successful) return toast(d.xhr?.status === 400 ? 'Check the recipients: the message was not sent.' : 'The message could not be sent.');
    const id = /data-outbox-id="([^"]+)"/.exec(d.xhr?.responseText ?? '')?.[1];
    if (id) { drafts.set(id, form); files.remember(id, snap.get(form) ?? []); }
    // A reply under the thread (v22 WP-B) knows its thread; a pane form uses what it replaced.
    const inline = form.classList.contains('inline');
    const thread = inline ? (form.querySelector<HTMLInputElement>('input[name=thread]')?.value ?? '') : before;
    const body = form.closest<HTMLElement>('.thread-body');
    form.remove();
    const after = form.querySelector<HTMLInputElement>('input[name=after]')?.value ?? '';
    const step = afterSend(inline, after, thread);
    if (step === 'advance') advanceFrom(thread, after);
    else if (step === 'back') back();
    else body?.focus({ preventScroll: true });
  });
  // Esc in the composer discards the form (islands/composer.ts); do not leave an empty pane behind.
  document.addEventListener('keydown', (e) => {
    const form = (e.target as Element | null)?.closest?.('#compose');
    if (e.key === 'Escape' && form && !form.isConnected && !form.classList.contains('inline')) back();
  });
  window.addEventListener('outbox-cancelled', (e) => {
    const id = (e as CustomEvent<{ id?: string }>).detail?.id ?? '';
    const form = drafts.get(id);
    const p = pane();
    drafts.delete(id);
    if (!form || !p) { files.forget(id); return; }
    // The server moved the thread back (send and Done undone): the list shows it again.
    if (form.querySelector<HTMLInputElement>('input[name=after]')?.value !== 'stay') refresh();
    const thread = form.querySelector<HTMLInputElement>('input[name=thread]')?.value ?? '';
    const open = p.querySelector<HTMLElement>('article[data-thrid]')?.dataset.thrid ?? null;
    const slot = p.querySelector<HTMLElement>('#reply-slot');
    if (slot && form.classList.contains('inline') && restorePlace(thread, open, true) === 'slot') {
      slot.replaceChildren(form);
      showSlot(slot);
      restoreFiles(form, id);
      form.dispatchEvent(new Event('draft-restored'));
      form.querySelector<HTMLTextAreaElement>('textarea[name=body]')?.focus({ preventScroll: true });
      return;
    }
    // An inline reply whose thread is no longer open (send and Done advanced): the full editor
    // with its context card, what was typed carried over (fix WP-2, R1).
    if (form.classList.contains('inline')) {
      void import('./islands/composer').then((m) => m.fullEditor(form)).then((next) => {
        if (!next) return;
        restoreFiles(next, id);
        next.dispatchEvent(new Event('draft-restored'));
      });
      return;
    }
    p.replaceChildren(form);
    restoreFiles(form, id);
    form.dispatchEvent(new Event('draft-restored'));
    document.getElementById('app')?.classList.add('has-pane');
    document.getElementById('list')?.setAttribute('inert', '');
    form.querySelector<HTMLTextAreaElement>('textarea[name=body]')?.focus();
  });
  window.addEventListener('outbox-status', (e) => {
    const d = (e as CustomEvent<{ id?: string; status?: string }>).detail;
    if (d?.id && d.status !== 'queued') { drafts.delete(d.id); files.forget(d.id); }
  });
}
