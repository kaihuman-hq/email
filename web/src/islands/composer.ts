import htmx from 'htmx.org';
import { enhanceRecipients } from './recipients';
import { drafts } from './drafts';
import { instantIntro } from './intro';
import { sendCheck } from './send-check';
import { separate } from './separate';
import { pref } from './actions';
import { KEYMAP, remap } from '../keymap';
import { translateKey } from '../keymap-core';

const AFTER: Record<string, string> = { done: 'then Done', waiting: 'then Waiting', stay: 'thread stays' };

/** After send (v21 D1): hidden `after` field (reply only; the server ignores it for new mail) and a
 * footer note naming it. Ctrl/⌘ Enter follows the setting, Ctrl/⌘ Shift D / L force Done / Waiting. */
function afterField(form: HTMLFormElement): HTMLInputElement | null {
  if (!form.querySelector('input[name=thread]')) return null;
  let f = form.querySelector<HTMLInputElement>('input[name=after]');
  if (!f) {
    f = Object.assign(document.createElement('input'), { type: 'hidden', name: 'after' });
    form.append(f);
  }
  return f;
}
const forwarding = (form: HTMLFormElement): boolean => form.querySelector<HTMLInputElement>('input[name=mode]:checked')?.value === 'forward';
/** The composer key (Ctrl/⌘ Shift + letter) with the user's remap applied: the original letter, or 'dead'. */
const composeKey = (e: KeyboardEvent): string => translateKey(e.key, remap(), KEYMAP, 'compose');
function setAfter(form: HTMLFormElement, v?: string): void {
  const f = afterField(form);
  if (!f) return;
  const p = pref('after_send');
  // A forward is not an answer: the thread stays where it is.
  f.value = forwarding(form) ? 'stay' : (v ?? (p && p in AFTER ? p : 'done'));
  const line = form.querySelector<HTMLElement>('[data-send-summary]');
  let note = form.querySelector<HTMLElement>('[data-after-note]');
  if (line && !note) {
    note = Object.assign(document.createElement('span'), { className: 'after-note' });
    note.dataset.afterNote = '';
    line.after(note);
  }
  if (note) note.textContent = ` · ${AFTER[f.value]}`;
}

function enhance(form: HTMLFormElement): void {
  if (form.dataset.enhanced) return;
  form.dataset.enhanced = '1';
  const ta = form.querySelector<HTMLTextAreaElement>('textarea[name=body]');
  const grow = () => {
    if (!ta) return;
    ta.style.height = 'auto';
    ta.style.height = ta.scrollHeight + 'px';
  };
  enhanceRecipients(form);
  separate(form);
  drafts(form);
  sendCheck(form);
  ta?.addEventListener('input', grow);
  grow();
  form.addEventListener('keydown', (e) => {
    const mod = e.metaKey || e.ctrlKey;
    if (mod && e.key === 'Enter') {
      e.preventDefault();
      setAfter(form);
      htmx.trigger(form, 'submit');
    } else if (mod && e.shiftKey && composeKey(e) === 'd') {
      e.preventDefault();
      setAfter(form, 'done');
      htmx.trigger(form, 'submit');
    } else if (mod && e.shiftKey && composeKey(e) === 'l') {
      e.preventDefault();
      // L ("later"), not W: Ctrl+Shift+W closes the window in Chrome / Firefox and cannot be caught.
      setAfter(form, 'waiting');
      htmx.trigger(form, 'submit');
    } else if (mod && e.shiftKey && composeKey(e) === 'i') {
      e.preventDefault();
      instantIntro();
    } else if (e.key === 'Escape') {
      // Closes; what was typed stays as a draft (islands/drafts.ts).
      e.preventDefault();
      const body = form.closest<HTMLElement>('.thread-body');
      form.remove();
      // Inline reply (v22 WP-B): the first Esc closes only the form, the reader stays.
      if (form.classList.contains('inline')) { e.stopPropagation(); body?.focus({ preventScroll: true }); }
    }
  });
  setAfter(form);
  form.addEventListener('change', (e) => { if ((e.target as HTMLInputElement).name === 'mode') setAfter(form); });
  // `c` (new mail) and forwards: an empty To gets the focus; replies keep it in the body.
  const to = form.querySelector<HTMLInputElement>('input[name=to]');
  if ((!form.querySelector('input[name=thread]') || forwarding(form)) && to && !to.value.trim()) to.focus();
  else ta?.focus({ preventScroll: form.classList.contains('inline') });
  form.querySelector('[data-full-editor]')?.addEventListener('click', () => { void fullEditor(form); });
}

/** "Full editor" (inline reply): the same reply in `#pane` with what was typed carried over,
 * files included. Also used when an undone send-and-Done gives an inline reply back while its
 * thread is no longer open (fix WP-2, R1): the pane form has the context card. Resolves to the
 * new form (null when it did not load). */
export function fullEditor(form: HTMLFormElement): Promise<HTMLFormElement | null> {
  const thread = form.querySelector<HTMLInputElement>('input[name=thread]')?.value;
  if (!thread) return Promise.resolve(null);
  const atts = form.querySelector<HTMLInputElement>('input[name=atts]')?.dataset.meta ?? '';
  const mode = form.querySelector<HTMLInputElement>('input[name=mode]:checked')?.value ?? 'reply';
  const keep = new Map<string, string>();
  for (const f of form.querySelectorAll<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>('[name]')) {
    if (f.type !== 'radio' && f.type !== 'hidden' && f.type !== 'file') keep.set(f.name, f.value);
  }
  const m = mode === 'reply' ? '' : `&mode=${encodeURIComponent(mode)}`;
  return htmx.ajax('get', `/compose?thread=${encodeURIComponent(thread)}${m}`, '#pane').then(() => {
    const next = document.getElementById('compose');
    if (!(next instanceof HTMLFormElement) || next === form) return null;
    for (const [n, v] of keep) {
      const f = next.querySelector<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>(`[name="${CSS.escape(n)}"]`);
      if (f && f.type !== 'radio') f.value = v;
    }
    // Drafts save on input; the grow handler sizes the body.
    next.querySelector('textarea[name=body]')?.dispatchEvent(new Event('input', { bubbles: true }));
    if (atts && atts !== '[]') {
      next.dataset.draftAtts = atts;
      next.dispatchEvent(new CustomEvent('draft-atts', { detail: JSON.parse(atts) as unknown }));
    }
    next.querySelector<HTMLTextAreaElement>('textarea[name=body]')?.focus();
    return next;
  }, () => null);
}

export function composer(el: HTMLElement): void {
  const run = () => {
    const f = document.getElementById('compose');
    if (f instanceof HTMLFormElement) enhance(f);
  };
  document.body.addEventListener('htmx:afterSwap', run);
  run();
  void el;
}
