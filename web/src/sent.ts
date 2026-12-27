// Leaving the compose view: after a successful send (or a discard) go back to what was there
// before, the thread being answered or the list. The "Sending… Undo" toast stays; if the send is
// undone the draft comes back as it was.
import { closeReader, openRow, openThread, pref, refresh, showSlot } from './islands/actions';
import { advanceTarget } from './advance-core';
import { listItems } from './prefetch';
import { removeRows, setCursor } from './list';
import { task, type Task } from './progress';
import { sendStage } from './progress-core';
import { addresses } from './islands/separate-core';
import { SentFiles, parseMeta, type Att } from './attach-core';
import { afterSend, restorePlace } from './reply-slot-core';
import { queueFirst } from './net';
import { toast } from './toast';
import './v22-b.css';

interface Detail { elt?: Element; target?: Element; successful?: boolean; xhr?: XMLHttpRequest; formData?: FormData; parameters?: Record<string, string> }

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

const sending = new WeakMap<Element, Task>(); // compose form -> its "Sending…" status pill

/** The send stage line: "Sending to 4 recipients…" for a separate send, else "Sending…". */
function startSend(form: HTMLFormElement): void {
  const to = form.querySelector<HTMLInputElement>('input[name=to]')?.value ?? '';
  const sep = !!form.querySelector<HTMLInputElement>('input[name=separate]:checked');
  sending.get(form)?.done();
  sending.set(form, task('Sending').step(sendStage(0, 0, addresses(to).length, sep)));
}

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

/** The compose form after its mail was handed over (to the server, or to the device queue
 * offline): remember it for undo, then go back to what was there before. */
function handedOver(form: HTMLFormElement, id: string | undefined): void {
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
}

/** Offline (native-feel): the mail goes to the device queue (`offline-queue.ts`) and is sent once
 * the network answers. Its one-time `client_key` makes a replay after a lost answer harmless. */
async function queueMail(form: HTMLFormElement, data: FormData): Promise<void> {
  const q = await import('./offline-queue');
  const body = new URLSearchParams();
  data.forEach((v, k) => { if (typeof v === 'string') body.append(k, v); });
  const { local, item } = await q.queueSend(body);
  delete form.dataset.sendKey; // the queued mail owns it; a restored form gets a new one
  snap.set(form, parseMeta(form.querySelector<HTMLInputElement>('input[name=atts]')?.dataset.meta));
  // The form's own listeners (drafts.ts, attachments.ts) take this as a finished send.
  form.dispatchEvent(new CustomEvent('htmx:afterRequest', { bubbles: false, detail: { successful: true, elt: form } }));
  handedOver(form, local);
  const label = new URLSearchParams(body).get('to') ? ` ${(await import('./offline-core')).sendLabel(body.toString())}` : '';
  toast(`Mail${label} waits for a connection`, () => {
    void q.take(item).then((had) => {
      if (had) window.dispatchEvent(new CustomEvent('outbox-cancelled', { detail: { id: local } }));
      else toast('Already handed to the server: use Undo on its Sending note.');
    });
  });
}

export function initSent(): void {
  // Every mail carries a one-time key (`db::send_keys`): a send replayed after a lost answer is
  // answered with the first one, never sent twice. No connection: the mail is queued instead.
  document.body.addEventListener('htmx:configRequest', (e) => {
    const d = (e as CustomEvent<Detail>).detail;
    const form = d.elt;
    if (e.defaultPrevented || !(form instanceof HTMLFormElement) || form.id !== 'compose' || !d.parameters) return;
    form.dataset.sendKey ||= crypto.randomUUID();
    d.parameters.client_key = form.dataset.sendKey;
    if (!queueFirst() || !d.formData) return;
    e.preventDefault();
    void queueMail(form, d.formData);
  });
  // A queued mail reached the server's outbox: undo now cancels it there (`undo-toast.ts`).
  window.addEventListener('offline-sent', (e) => {
    const { local, id } = (e as CustomEvent<{ local?: string; id?: string }>).detail ?? {};
    const form = local ? drafts.get(local) : undefined;
    if (!local || !form) return;
    drafts.delete(local);
    const att = files.take(local);
    if (id) { drafts.set(id, form); files.remember(id, att); }
  });
  document.body.addEventListener('htmx:beforeSwap', (e) => {
    const d = (e as CustomEvent<Detail>).detail;
    if (d.target?.id !== 'pane' || d.target.querySelector(':scope > #compose')) return; // an inline form keeps the thread
    before = d.target.querySelector<HTMLElement>('article[data-thrid]')?.dataset.thrid ?? '';
  });
  document.body.addEventListener('htmx:beforeSend', (e) => {
    const f = (e as CustomEvent<Detail>).detail.elt;
    if (f instanceof HTMLFormElement && f.id === 'compose') startSend(f);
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
    const t = sending.get(form);
    sending.delete(form);
    if (!d.successful) {
      const st = d.xhr?.status ?? 0;
      // No answer at all: the mail waits on the device (its key stops a double send if the
      // server did get it).
      if (st === 0 && form.isConnected) {
        t?.done();
        const data = new FormData(form);
        if (form.dataset.sendKey) data.set('client_key', form.dataset.sendKey);
        void queueMail(form, data);
        return;
      }
      // Errors stay visible with Retry (the form is still there, nothing was sent).
      t?.fail(st === 400 ? 'Check the recipients: the message was not sent.' : st || 'network', () => { if (form.isConnected) form.requestSubmit(); });
      return;
    }
    t?.done(); // the undo toast (islands/undo-toast.ts) takes over
    delete form.dataset.sendKey; // sent: an undone and edited copy is a new mail
    handedOver(form, /data-outbox-id="([^"]+)"/.exec(d.xhr?.responseText ?? '')?.[1]);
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
