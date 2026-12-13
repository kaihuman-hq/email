// Agent draft banner (plan WP-C owner UI): the Send button is off until each first-contact
// recipient is ticked; the ticks fill the hidden `ack` field. The server checks the same rule.
import '../agent-draft.css';
import { ackValue, canSend, waitText, type Tick } from '../agent-draft-core';

export function agentDraft(el: HTMLElement): void {
  const form = el.closest('form');
  if (!form) return;
  const boxes = [...el.querySelectorAll<HTMLInputElement>('input[data-agent-tick]')];
  const ack = el.querySelector<HTMLInputElement>('input[data-agent-ack]');
  const send = form.querySelector<HTMLButtonElement>('.sheet-foot button[type=submit]');
  const note = Object.assign(document.createElement('span'), { className: 'agent-wait muted small' });
  note.setAttribute('role', 'status');
  send?.after(note);
  const ticks = (): Tick[] => boxes.map((b) => ({ addr: b.value, checked: b.checked }));
  const sync = () => {
    const t = ticks();
    if (ack) ack.value = ackValue(t);
    if (send) send.disabled = !canSend(t);
    note.textContent = waitText(t);
  };
  boxes.forEach((b) => b.addEventListener('change', sync));
  // Ctrl/⌘ Enter and requestSubmit() go around a disabled button: stop the request itself.
  form.addEventListener('htmx:confirm', (ev) => {
    if ((ev as CustomEvent<{ elt: Element }>).detail.elt === form && !canSend(ticks())) ev.preventDefault();
  }, true);
  sync();
}
