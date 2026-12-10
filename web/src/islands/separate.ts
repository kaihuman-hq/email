// "Send separately": checkbox under To, only for new mail with 2+ To addresses (rules in separate-core.ts).
// On: Cc / Bcc disabled + hint, footer line says "N separate emails to …".
import { active, addresses, noteSending, offer, summaryLine } from './separate-core';

export function separate(form: HTMLFormElement): void {
  const row = form.querySelector<HTMLElement>('[data-separate]');
  const box = row?.querySelector<HTMLInputElement>('input[name=separate]');
  if (!row || !box || form.querySelector('input[name=resend], input[name=thread]')) { row?.remove(); return; }
  const hint = form.querySelector<HTMLElement>('[data-separate-hint]');
  const to = form.querySelector<HTMLInputElement>('input[name=to]');
  const cc = form.querySelector<HTMLInputElement>('input[name=cc]');
  const bcc = form.querySelector<HTMLInputElement>('input[name=bcc]');
  const line = form.querySelector<HTMLElement>('[data-send-summary]');
  const plain = line?.textContent ?? '';
  const sync = () => {
    const ok = offer(to?.value ?? '');
    if (!ok) box.checked = false;
    row.hidden = !ok;
    const on = ok && box.checked;
    for (const f of [cc, bcc]) if (f) f.disabled = on;
    if (hint) hint.hidden = !on;
    // Cc / Bcc already filled: the server would answer 400, so the toggle cannot be on.
    const clash = !active(true, to?.value ?? '', on ? '' : cc?.value ?? '', on ? '' : bcc?.value ?? '');
    box.disabled = ok && !on && clash;
    box.title = box.disabled ? 'Clear Cc and Bcc to send separately' : '';
    if (line) line.textContent = on ? summaryLine(to?.value ?? '') : plain;
  };
  to?.addEventListener('input', sync);
  to?.addEventListener('change', sync);
  cc?.addEventListener('input', sync);
  bcc?.addEventListener('input', sync);
  box.addEventListener('change', () => { sync(); form.dispatchEvent(new Event('change', { bubbles: true })); });
  form.addEventListener('draft-restored', () => sync());
  form.addEventListener('draft-atts', () => sync()); // a draft was filled in (drafts.ts)
  form.addEventListener('htmx:configRequest', () => {
    noteSending(active(box.checked, to?.value ?? '', '', '') ? addresses(to?.value ?? '').length : 0);
  });
  sync();
}
