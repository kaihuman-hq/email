// Send checks (v20 WP-E): runs on the compose form's request (`htmx:confirm`), rules in send-core.ts.
// Bad address: blocked, field marked. Missing attachment / empty subject: one dialog,
// Enter = send anyway, Esc = back to the body.
import { CONFIRM_TEXT, check, type Result } from '../send-core';
import { confirmText } from './separate-core';
import { toast } from '../toast';

const val = (f: HTMLFormElement, n: string) => (f.elements.namedItem(n) as HTMLInputElement | null)?.value ?? '';

const sepOn = (f: HTMLFormElement): boolean => !!f.querySelector<HTMLInputElement>('input[name=separate]:checked');

function hasFile(f: HTMLFormElement): boolean {
  if (val(f, 'atts')) return true;
  const fwd = f.querySelector<HTMLElement>('[data-att-fwd]');
  if (!fwd || fwd.hidden) return false;
  const dropped = new Set(val(f, 'fwd_drop').split(',').filter(Boolean).map(Number));
  return [...fwd.querySelectorAll<HTMLElement>('[data-fwd]')].some((li) => !dropped.has(Number(li.dataset.fwd)));
}

function ask(lines: string[]): Promise<boolean> {
  return new Promise((resolve) => {
    const dlg = document.createElement('dialog');
    dlg.className = 'confirm-all send-check';
    dlg.setAttribute('aria-label', 'Check before sending');
    for (const t of lines) dlg.append(Object.assign(document.createElement('p'), { textContent: t }));
    const back = Object.assign(document.createElement('button'), { type: 'button', className: 'btn', textContent: 'Back' });
    const go = Object.assign(document.createElement('button'), { type: 'button', className: 'btn btn-primary', textContent: 'Send anyway' });
    go.dataset.sendAnyway = '1';
    const foot = Object.assign(document.createElement('div'), { className: 'confirm-foot' });
    foot.append(back, go);
    dlg.append(foot);
    document.body.append(dlg);
    const end = (v: boolean) => { dlg.close(); dlg.remove(); resolve(v); };
    back.onclick = () => end(false);
    go.onclick = () => end(true);
    dlg.addEventListener('cancel', (e) => { e.preventDefault(); end(false); });
    dlg.showModal();
    go.focus();
  });
}

function mark(form: HTMLFormElement, block: Result['block']): void {
  for (const { field, bad } of block) {
    const el = form.elements.namedItem(field) as HTMLInputElement | null;
    el?.classList.add('field-bad');
    el?.setAttribute('aria-invalid', 'true');
    el?.addEventListener('input', () => { el.classList.remove('field-bad'); el.removeAttribute('aria-invalid'); }, { once: true });
    if (el && field === block[0]!.field) el.focus();
    toast(`Not an email address: ${bad.join(', ')}`);
  }
}

export function sendCheck(form: HTMLFormElement): void {
  form.addEventListener('htmx:confirm', (ev) => {
    const d = (ev as CustomEvent<{ elt: Element; issueRequest: (skip?: boolean) => void }>).detail;
    if (d.elt !== form) return;
    if (form.dataset.skipCheck) { delete form.dataset.skipCheck; return; }
    const r = check({ to: val(form, 'to'), cc: val(form, 'cc'), bcc: val(form, 'bcc'), subject: val(form, 'subject'), body: val(form, 'body'), hasFile: hasFile(form), separate: sepOn(form) });
    if (!r.block.length && !r.confirm.length) return;
    ev.preventDefault();
    if (r.block.length) { mark(form, r.block); return; }
    void ask([...(r.emails ? [confirmText(r.emails)] : []), ...r.confirm.map((c) => CONFIRM_TEXT[c])]).then((ok) => {
      if (ok) d.issueRequest(true);
      else form.querySelector<HTMLTextAreaElement>('textarea[name=body]')?.focus();
    });
  });
}
