import htmx from 'htmx.org';
import { enhanceRecipients } from './recipients';
import { drafts } from './drafts';
import { instantIntro } from './intro';
import { sendCheck } from './send-check';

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
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
      e.preventDefault();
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
  ta?.focus();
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
