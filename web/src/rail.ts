// Collapsible agenda rail: `html[data-rail=open]` (set before paint by theme-init.js) drives the CSS.
import { RAIL_KEY, railLabel, todayCount } from './rail-core';

const root = document.documentElement;
const isOpen = () => root.getAttribute('data-rail') === 'open';

function sync(): void {
  const b = document.getElementById('rail-toggle');
  if (!b) return;
  const open = isOpen();
  b.setAttribute('aria-expanded', String(open));
  b.title = railLabel(open);
  b.setAttribute('aria-label', railLabel(open));
}

function count(): void {
  const a = document.querySelector<HTMLElement>('#agenda .agenda');
  const n = document.querySelector<HTMLElement>('#rail-toggle .rail-n');
  if (!n) return;
  const days = [...(a?.querySelectorAll<HTMLElement>('.agenda-day') ?? [])]
    .map((s) => ({ day: s.dataset.day ?? '', n: s.querySelectorAll('.agenda-event').length }));
  const k = todayCount(days, a?.dataset.today ?? null);
  n.textContent = k ? String(k) : '';
  n.hidden = !k;
  n.title = k ? `${k} today` : '';
}

export function toggleRail(): void {
  const open = !isOpen();
  if (open) root.setAttribute('data-rail', 'open');
  else root.removeAttribute('data-rail');
  try { localStorage.setItem(RAIL_KEY, open ? '1' : '0'); } catch { /* private mode: session only */ }
  sync();
}

function initRail(): void {
  sync();
  count();
  document.addEventListener('click', (e) => {
    if ((e.target as Element).closest?.('[data-rail-toggle]')) toggleRail();
  });
  document.addEventListener('htmx:afterSettle', (e) => {
    if ((e.target as Element).id === 'agenda') count();
  });
}

// Loaded once as a chunk after the first rows (main.ts) or by the palette.
initRail();
