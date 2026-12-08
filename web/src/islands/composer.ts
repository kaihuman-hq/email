import htmx from 'htmx.org';
import { enhanceRecipients } from './recipients';
import { drafts } from './drafts';
import { instantIntro } from './intro';
import { sendCheck } from './send-check';
import { pref } from './actions';

const AFTER: Record<string, string> = { done: 'then Done', waiting: 'then Waiting', stay: 'thread stays' };

/** After send (v21 D1): hidden `after` field (reply only; the server ignores it for new mail) and a
 * footer note naming it. Ctrl/⌘ Enter follows the setting, Ctrl/⌘ Shift D / W force Done / Waiting. */
function afterField(form: HTMLFormElement): HTMLInputElement | null {
  if (!form.querySelector('input[name=thread]')) return null;
  let f = form.querySelector<HTMLInputElement>('input[name=after]');
  if (!f) {
    f = Object.assign(document.createElement('input'), { type: 'hidden', name: 'after' });
    form.append(f);
  }
  return f;
}
function setAfter(form: HTMLFormElement, v?: string): void {
  const f = afterField(form);
  if (!f) return;
  const p = pref('after_send');
  f.value = v ?? (p && p in AFTER ? p : 'done');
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
    } else if (mod && e.shiftKey && (e.key.toLowerCase() === 'd' || e.key.toLowerCase() === 'w')) {
      e.preventDefault();
      setAfter(form, e.key.toLowerCase() === 'd' ? 'done' : 'waiting');
      htmx.trigger(form, 'submit');
    } else if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === 'i') {
      e.preventDefault();
      instantIntro();
    } else if (e.key === 'Escape') {
      // Closes; what was typed stays as a draft (islands/drafts.ts).
      e.preventDefault();
      form.remove();
    }
  });
  setAfter(form);
  // `c` (new mail): an empty To gets the focus; replies keep it in the body.
  const to = form.querySelector<HTMLInputElement>('input[name=to]');
  if (!form.querySelector('input[name=thread]') && to && !to.value.trim()) to.focus();
  else ta?.focus();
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
