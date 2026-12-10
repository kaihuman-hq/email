// Progress system (browser part; pure rules in progress-core.ts). One place that tells the user
// what is running:
//  (a) top bar under #bar for any htmx request or tracked fetch running > 250 ms (`track`);
//  (b) busy state of the control that started it (`busy`, automatic for htmx forms / `.btn`
//      buttons, label from `data-busy-label` or "Send" -> "Sending…"; `data-no-progress` opts out);
//  (c) `task(label)` -> `.step()`, `.done()`, `.fail(err, retry)`: a status pill for long work
//      (pill code in the lazy chunk progress-task.ts).
import { setBusyHook } from './net';
import './progress.css';
import { Meter, busyText } from './progress-core';
import { toast } from './toast';
import { afterFirstList } from './after-paint';

const meter = new Meter();
let showT: ReturnType<typeof setTimeout> | undefined;
let hideT: ReturnType<typeof setTimeout> | undefined;
const barEl = (): HTMLElement | null => document.getElementById('progress-bar');

export function begin(): () => void {
  const d = meter.begin();
  clearTimeout(hideT);
  if (d >= 0) showT = setTimeout(() => { if (meter.show(performance.now())) barEl()?.classList.add('on'); }, d);
  let ended = false;
  return () => {
    if (ended) return;
    ended = true;
    const h = meter.end(performance.now());
    if (h < 0) return;
    clearTimeout(showT);
    hideT = setTimeout(() => { if (meter.hide()) barEl()?.classList.remove('on'); }, h);
  };
}

/** Count `p` in the top bar until it settles; returns `p`. */
export function track<T>(p: Promise<T>): Promise<T> {
  const end = begin();
  p.then(end, end);
  return p;
}

/** Mark a control busy (aria-busy, disabled, spinner, label swap). Returns the restore function. */
export function busy(el: HTMLElement, label?: string): () => void {
  if (el.getAttribute('aria-busy') === 'true') return () => undefined;
  const b = el as HTMLButtonElement;
  const wasDisabled = b.disabled;
  const text = [...el.childNodes].reverse().find((n) => n.nodeType === 3 && n.textContent!.trim());
  const old = text?.textContent ?? '';
  const next = busyText(old, label ?? el.dataset.busyLabel);
  el.setAttribute('aria-busy', 'true');
  el.classList.add('is-busy');
  if ('disabled' in b) b.disabled = true;
  if (text && next) text.textContent = ` ${next}`;
  return () => {
    // Morphed meanwhile (aria-busy gone): the new markup's state wins. A removed form (sent) is
    // restored too: undo puts it back.
    if (el.getAttribute('aria-busy') !== 'true') return;
    el.removeAttribute('aria-busy');
    el.classList.remove('is-busy');
    if ('disabled' in b) b.disabled = wasDisabled;
    if (text && next) text.textContent = old;
  };
}

export interface Task {
  step(text: string, n?: number, of?: number): Task;
  done(text?: string): void;
  fail(err: unknown, retry?: () => void): void;
}

/** A long multi-step job, shown as a status pill (`role=status`, chunk progress-task.ts) when it
 * runs longer than 250 ms; after 10 s it says "Still working…". Errors stay until dismissed. */
export function task(label: string): Task {
  const started = performance.now();
  const end = begin();
  const ops: ((t: Task) => void)[] = [];
  let real: Task | undefined;
  import('./progress-task').then((m) => {
    real = m.pill(label, end, started);
    for (const f of ops.splice(0)) f(real);
  }, () => {
    end();
    // No chunk (offline after a deploy): errors must still show, now and later.
    real = { step: () => t, done: () => undefined, fail: () => toast(`${label} failed. Check the connection.`) };
    for (const f of ops.splice(0)) f(real);
  });
  const call = (f: (t: Task) => void) => { if (real) f(real); else ops.push(f); };
  const t: Task = {
    step: (text, n, of) => { call((r) => r.step(text, n, of)); return t; },
    done: (text) => call((r) => r.done(text)),
    fail: (err, retry) => call((r) => r.fail(err, retry)),
  };
  return t;
}

interface Detail { elt?: Element; xhr?: XMLHttpRequest; requestConfig?: { triggeringEvent?: Event } }

/** The control that started an htmx request: a form's submitter, else a `.btn` button. */
function control(d: Detail): HTMLElement | null {
  const elt = d.elt;
  if (!(elt instanceof HTMLElement) || elt.closest('[data-no-progress]')) return null;
  if (elt instanceof HTMLFormElement) {
    // Only a submit: forms sent on input / keyup (search, filters) keep their button.
    const ev = d.requestConfig?.triggeringEvent;
    if (ev && ev.type !== 'submit') return null;
    const s = (ev as SubmitEvent | undefined)?.submitter;
    return (s instanceof HTMLElement ? s : null) ?? elt.querySelector<HTMLElement>('[type=submit]');
  }
  if (elt.matches('button.btn, [data-busy-label]')) return elt;
  return null;
}

/** Wire htmx requests into the top bar and busy controls; adds the bar under #bar. */
export function initProgress(): void {
  setBusyHook(begin);
  // Preload the pill chunk once the first list is up, so a task shows without a fetch.
  afterFirstList(() => setTimeout(() => void import('./progress-task').catch(() => undefined), 1500));
  if (!barEl()) {
    const bar = document.createElement('div');
    bar.id = 'progress-bar';
    bar.setAttribute('aria-hidden', 'true');
    (document.getElementById('bar') ?? document.body).append(bar);
  }
  document.body.addEventListener('htmx:beforeSend', (e) => {
    const d = (e as CustomEvent<Detail>).detail;
    if (!d.xhr || d.elt?.closest('[data-no-progress]')) return;
    const end = begin();
    const c = control(d);
    const restore = c ? busy(c) : undefined;
    d.xhr.addEventListener('loadend', () => { end(); restore?.(); }, { once: true });
  });
}
