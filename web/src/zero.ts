// Inbox-zero game: reports the local day to the server (load + `mail-changed`, debounced) and,
// on the first zero of the day, adds a calm line and a ring pulse to the empty state / zen.
import { celebrate, localDay, type Tick } from './zero-core';
import htmx from 'htmx.org';
import { toast } from './toast';

const KEY = 'zero-shown';
let line: string | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;
let off = false;

function shown(): string | null {
  try { return localStorage.getItem(KEY); } catch { return null; }
}

function apply(): void {
  if (!line) return;
  const targets = [
    { host: document.querySelector<HTMLElement>('.empty-rich'), art: '.empty-art', after: '.empty-title' },
    { host: document.querySelector<HTMLElement>('.zen-done:not([hidden])'), art: '.zen-done-ring', after: '.zen-done-title' },
  ];
  let placed = false;
  for (const t of targets) {
    const h = t.host;
    if (!h || h.querySelector('.zero-line')) { placed ||= !!h; continue; }
    const p = document.createElement('p');
    p.className = 'zero-line';
    p.textContent = line;
    h.querySelector(t.after)?.after(p);
    h.querySelector(t.art)?.classList.add('zero-pulse');
    placed = true;
  }
  if (placed) line = null;
}

async function tick(): Promise<void> {
  if (off) return;
  const day = localDay(new Date());
  let t: Tick;
  try {
    const r = await fetch('/zero/tick', {
      method: 'POST',
      headers: { 'Content-Type': 'application/x-www-form-urlencoded', 'HX-Request': 'true' },
      body: `day=${day}`,
      credentials: 'same-origin',
    });
    if (!r.ok) return;
    t = (await r.json()) as Tick;
  } catch { return; }
  if (!t.on) { off = true; return; }
  // The facts chip loaded before the tick may still show yesterday (v23 R7).
  document.querySelectorAll<HTMLElement>('.empty-facts').forEach((f) => htmx.trigger(f, 'refresh'));
  const text = celebrate(t, shown(), day);
  if (!text) return;
  try { localStorage.setItem(KEY, day); } catch { /* private mode */ }
  line = text;
  apply();
  if (line) toast(text); // no empty state in view: a quiet toast instead
  line = null;
}

function schedule(delay = 2000): void {
  clearTimeout(timer);
  timer = setTimeout(() => void tick(), delay);
}

export function initZero(): void {
  document.body.addEventListener('mail-changed', () => schedule());
  document.body.addEventListener('htmx:afterSwap', apply);
  schedule(600);
}
