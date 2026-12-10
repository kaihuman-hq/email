// Send toast with an undo countdown. fix3: plain DOM and part of app.js (was a solid-js chunk), so a
// send in the first seconds after load shows its countdown at once and `z` (`undo-live.ts`) can undo
// it before any chunk has loaded.
import { live } from './undo-live';
import { takeSending, toastText } from './separate-core';

export const undoToast = (root: HTMLElement): void => {
  const id = root.dataset.outboxId ?? '';
  let left = Number(root.dataset.seconds ?? 10);
  let counting = true;
  let timer: ReturnType<typeof setInterval> | undefined;
  let safety: ReturnType<typeof setTimeout> | undefined;
  let removal: ReturnType<typeof setTimeout> | undefined;
  const emails = takeSending();
  const body = document.createElement('span');
  body.className = 'toast-body';
  root.textContent = '';
  root.append(body);

  let failed = false; // after "Send failed" every later text keeps the dismiss button
  const show = (text: string, close = false) => {
    body.textContent = text;
    if (!close && !failed) return;
    const x = document.createElement('button');
    x.type = 'button';
    x.className = 'toast-close';
    x.setAttribute('aria-label', 'Dismiss');
    x.textContent = '×';
    x.addEventListener('click', () => drop());
    body.append(x);
  };
  // The Undo button is made once; each tick only changes the text node (focus stays on the button).
  const secs = document.createTextNode('');
  const undoBtn = document.createElement('button');
  undoBtn.type = 'button';
  undoBtn.textContent = 'Undo';
  undoBtn.addEventListener('click', () => void undo());
  const countdown = () => {
    secs.data = emails >= 2 ? toastText(emails, left) : `Sending… ${left}s `;
    if (undoBtn.parentNode !== body) body.replaceChildren(secs, undoBtn);
  };
  const forget = () => { const i = live.indexOf(undo); if (i >= 0) live.splice(i, 1); };
  const cleanup = () => {
    forget();
    clearInterval(timer);
    clearTimeout(safety);
    clearTimeout(removal);
    window.removeEventListener('outbox-status', onStatus);
  };
  const drop = () => { cleanup(); root.remove(); };
  const finish = (delay = 1500) => { clearTimeout(removal); removal = setTimeout(drop, delay); };
  let msg = false;
  const endCountdown = () => {
    forget();
    clearInterval(timer);
    counting = false;
    if (!msg) { msg = true; show('Sending…'); }
    safety = setTimeout(drop, 120_000);
  };
  const apply = (status: string) => {
    msg = true;
    switch (status) {
      case 'sending': show(emails >= 2 ? `Sending ${emails} emails…` : 'Sending…'); break;
      case 'queued': show('Retrying…'); break;
      case 'sent': show(emails >= 2 ? `Sent ${emails} emails` : 'Sent'); clearTimeout(safety); finish(1500); break;
      case 'sent_unarchived': show('Sent (saving to Sent Mail…)'); clearTimeout(safety); finish(3000); break;
      case 'failed': failed = true; show('Send failed'); clearTimeout(safety); clearTimeout(removal); break;
    }
  };
  // Background tabs throttle the countdown: the server may report before it ends.
  // Any status means the undo window is over, so stop counting and show it.
  function onStatus(e: Event): void {
    const d = (e as CustomEvent<{ id: string; status: string }>).detail;
    if (!d || d.id !== id) return;
    if (counting) endCountdown();
    apply(d.status);
  }
  async function undo(): Promise<void> {
    forget();
    clearInterval(timer);
    counting = false;
    msg = true;
    try {
      const r = await fetch('/outbox/' + encodeURIComponent(id), { method: 'DELETE' });
      show(r.ok ? 'Cancelled' : 'Too late');
      // The draft is given back to the compose view (src/sent.ts).
      if (r.ok) window.dispatchEvent(new CustomEvent('outbox-cancelled', { detail: { id } }));
    } catch {
      show('Too late');
    }
    finish();
  }

  countdown();
  live.push(undo);
  // A second send swaps `#toast-root` (htmx): the replaced toast must leave `live` and stop its timers.
  root.addEventListener('htmx:beforeCleanupElement', (e) => { if (e.target === root) cleanup(); });
  window.addEventListener('outbox-status', onStatus);
  timer = setInterval(() => {
    left -= 1;
    if (left <= 0 && counting) endCountdown();
    else if (counting) countdown();
  }, 1000);
};
