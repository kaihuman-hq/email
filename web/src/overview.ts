// Overview grid (`/overview`, server: web/overview.rs). The quadrant focus and its keys live in
// list.ts / islands/keys.ts (also the Feed | Records tab, `switchTab`); here: tab clicks and the
// "start here on wide screens" toggle, kept per browser.
import { switchTab } from './list';
const KEY = 'overview-first';
const WIDE = 1600;

function stored(): boolean {
  try { return localStorage.getItem(KEY) === '1'; } catch { return false; }
}

/** The overview is the start view: chosen in this browser and the window is wide enough. */
export const overviewFirst = (): boolean => stored() && innerWidth >= WIDE;

function paint(): void {
  document.querySelector('[data-overview-default]')?.setAttribute('aria-pressed', String(stored()));
}

export function initOverview(): void {
  document.addEventListener('click', (e) => {
    const tab = (e.target as Element).closest<HTMLElement>('[data-quad-tab]');
    if (tab) { switchTab(tab.dataset.quadTab); return; }
    if (!(e.target as Element).closest('[data-overview-default]')) return;
    try { localStorage.setItem(KEY, stored() ? '0' : '1'); } catch { /* private mode: not remembered */ }
    paint();
  });
  document.body.addEventListener('htmx:afterSwap', paint);
}
