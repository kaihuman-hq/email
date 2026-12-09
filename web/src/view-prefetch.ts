// v22 WP-A: after the first rows are painted, fetch the views reached by `g o` / `g h` / `g f` / `g a`
// into the list cache when the browser is idle, so the switch paints a copy at once (`main.ts`).
// Again on `mail-changed` / `list-stale`, at most once per 10 s and only while the tab is visible.
import { afterFirstList } from './after-paint';
import { lists, shown } from './list-cache.ts';
import { Gate, targets } from './view-prefetch-core';

const gate = new Gate(10_000);
let busy = false;

const idle = (f: () => void) =>
  ('requestIdleCallback' in window ? requestIdleCallback(() => f(), { timeout: 2000 }) : setTimeout(f, 300));

async function run(): Promise<void> {
  if (busy || document.visibilityState !== 'visible' || !gate.ok(Date.now())) return;
  busy = true;
  try {
    // One at a time: the list on screen and its own refreshes keep the connection first.
    for (const url of targets(shown.url, new Date().getTimezoneOffset())) {
      const r = await fetch(url, { headers: { 'HX-Request': 'true' }, credentials: 'same-origin' }).catch(() => null);
      if (!r || !r.ok) break;
      const html = await r.text();
      if (url !== shown.url) lists.put(url, html);
    }
  } finally {
    busy = false;
  }
}

export function initViewPrefetch(): void {
  afterFirstList(() => idle(() => void run()));
  const again = () => idle(() => void run());
  document.body.addEventListener('mail-changed', again);
  document.body.addEventListener('list-stale', again);
}
