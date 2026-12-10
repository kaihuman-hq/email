// Status pill of `progress.task()` (lazy chunk: loaded on the first task, preloaded on idle).
import { SHOW_AFTER, stepText } from './progress-core';
import { errorText, stillText } from './progress-text';
import type { Task } from './progress';

function root(): HTMLElement {
  let r = document.getElementById('progress-root');
  if (!r) {
    r = document.createElement('div');
    r.id = 'progress-root';
    r.setAttribute('role', 'status');
    r.setAttribute('aria-live', 'polite');
    const t = document.getElementById('toast-root');
    if (t) t.after(r); else document.body.append(r);
  }
  return r;
}

const button = (text: string, cls: string, fn: () => void): HTMLButtonElement => {
  const b = Object.assign(document.createElement('button'), { type: 'button', className: cls, textContent: text });
  b.addEventListener('click', fn);
  return b;
};

/** The pill behind `task()` (progress.ts); `end` stops its top-bar count. */
export function pill(label: string, end: () => void, started: number): Task {
  const el = document.createElement('div');
  el.className = 'progress-pill';
  const spin = Object.assign(document.createElement('span'), { className: 'spin' });
  spin.setAttribute('aria-hidden', 'true');
  const line = Object.assign(document.createElement('span'), { className: 'pp-text', textContent: stepText(label) });
  const still = Object.assign(document.createElement('span'), { className: 'pp-still' });
  el.append(spin, line, still);
  const t0 = performance.now();
  // Shown only when the job is still running after SHOW_AFTER (fast jobs stay silent).
  const showT2 = setTimeout(() => root().append(el), Math.max(0, SHOW_AFTER - (performance.now() - started)));
  const tick = setInterval(() => { still.textContent = stillText(performance.now() - t0); }, 1000);
  let over = false;
  const close = () => { clearInterval(tick); clearTimeout(showT2); end(); };
  const t: Task = {
    step(text, n, of) { if (!over) line.textContent = stepText(text, n, of); return t; },
    done(text) {
      if (over) return;
      over = true;
      close();
      if (!text || !el.isConnected) { el.remove(); return; }
      el.classList.add('ok');
      line.textContent = text;
      still.textContent = '';
      setTimeout(() => el.remove(), 2000);
    },
    fail(err, retry) {
      if (over) return;
      over = true;
      close();
      el.className = 'progress-pill bad';
      el.setAttribute('role', 'alert');
      line.textContent = `${label.replace(/…$/, '')} failed: ${errorText(err)}`;
      still.textContent = '';
      spin.remove();
      if (retry) el.append(button('Retry', 'pp-btn', () => { el.remove(); retry(); }));
      el.append(button('×', 'pp-btn toast-close', () => el.remove()));
      el.lastElementChild!.setAttribute('aria-label', 'Dismiss');
      if (!el.isConnected) root().append(el);
    },
  };
  return t;
}
