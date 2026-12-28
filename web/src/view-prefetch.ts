// v22 WP-A: after the first rows are painted, fetch the views reached by `g o` / `g h` / `g f` / `g a`
// into the list cache when the browser is idle, so the switch paints a copy at once (`main.ts`).
// Again on `mail-changed` / `list-stale`, at most once per 10 s and only while the tab is visible.
import { afterFirstList } from './after-paint';
import { lists, shown } from './list-cache.ts';
import { Gate, targets } from './view-prefetch-core';
import { views } from './view-park-hook';

const gate = new Gate(10_000);
let busy = false;
/** fix WP-1: a change came while the gate was shut or a run was busy; the copies are stale
 * until the trailing run (at most 10 s later) fetches them again. */
let stale = false;
let trailing = 0;

const idle = (f: () => void) =>
  ('requestIdleCallback' in window ? requestIdleCallback(() => f(), { timeout: 2000 }) : setTimeout(f, 300));

function later(): void {
  stale = true;
  if (trailing) return;
  trailing = window.setTimeout(() => { trailing = 0; idle(() => void run()); }, gate.wait(Date.now()) + 50);
}

async function run(): Promise<void> {
  if (document.visibilityState !== 'visible') { stale = true; return; }
  if (busy || !gate.ok(Date.now())) { later(); return; }
  stale = false;
  busy = true;
  try {
    // One at a time: the list on screen and its own refreshes keep the connection first.
    for (const url of targets(shown.url, new Date().getTimezoneOffset())) {
      const r = await fetch(url, { headers: { 'HX-Request': 'true' }, credentials: 'same-origin' }).catch(() => null);
      if (!r || !r.ok) break;
      const html = await r.text();
      if (url !== shown.url) { lists.put(url, html); views.build(url, html); }
    }
  } finally {
    busy = false;
    if (stale) later();
  }
}

export function initViewPrefetch(): void {
  afterFirstList(() => idle(() => void run()));
  const again = () => idle(() => void run());
  document.body.addEventListener('mail-changed', again);
  document.body.addEventListener('list-stale', again);
  document.addEventListener('visibilitychange', () => { if (stale && document.visibilityState === 'visible') again(); });
}
