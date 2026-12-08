// Instant intro (v15): in a reply form, switch to Reply all, move the sender to Bcc and thank
// them (intro-core.ts). Button `[data-act=intro]` in the reply bar, palette, Ctrl/⌘ Shift I.
import { intro } from '../intro-core';
import { toast } from '../toast';

export function instantIntro(): boolean {
  const form = document.querySelector<HTMLFormElement>('form#compose');
  const bar = form?.querySelector<HTMLElement>('.reply-bar');
  if (!form || !bar) { toast('Instant intro works in a reply: press r first.'); return false; }
  const all = form.querySelector<HTMLInputElement>('input[name=mode][value=all]');
  if (all && !all.checked) {
    all.checked = true;
    all.dispatchEvent(new Event('change', { bubbles: true })); // reply.ts fills To / Cc
  }
  const f = (n: string) => form.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[name=${n}]`);
  const [to, cc, bcc, body] = [f('to'), f('cc'), f('bcc'), f('body')];
  if (!to || !cc || !bcc || !body) return false;
  const r = intro({ to: to.value, cc: cc.value, bcc: bcc.value, body: body.value }, bar.dataset.fromAddr ?? '', bar.dataset.fromName ?? '');
  if (!r.to) { toast('Nobody else to write to: the introducer was the only recipient.'); return false; }
  to.value = r.to; cc.value = r.cc; bcc.value = r.bcc; body.value = r.body;
  body.dispatchEvent(new Event('input', { bubbles: true })); // autosave + grow
  body.focus();
  const at = r.body.indexOf('\n\n') + 2;
  body.setSelectionRange(at, at);
  return true;
}

document.addEventListener('click', (e) => {
  if ((e.target as Element).closest?.('[data-act=intro]')) { e.preventDefault(); instantIntro(); }
});
