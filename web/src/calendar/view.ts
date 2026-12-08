// v21: the calendar (grid, editor, keys, CSS) is its own chunk, loaded on first use: `#calendar`,
// `g k` / the palette, an invite's "Show in calendar". The grid itself lives in `grid.ts`.
import type { Action } from './keys-core.ts';

type Mod = typeof import('./calendar.ts');
let mod: Promise<Mod> | undefined;
const load = (): Promise<Mod> => (mod ??= import('./calendar.ts').catch((e: unknown) => {
  // The chunk is gone (a deploy since this tab loaded): the next try reloads the page once.
  mod = undefined;
  if (!sessionStorage.getItem('cal-chunk-reload')) {
    try { sessionStorage.setItem('cal-chunk-reload', '1'); } catch { /* private mode */ }
    location.reload();
  }
  throw e;
}));

/** Public: run a palette command, loading the calendar first. */
export function calendarCommand(a: Action | 'connect' | 'disconnect'): void {
  void load().then((m) => m.calendarCommand(a), () => undefined);
}

export function initCalendar(): void {
  const check = () => {
    if (mod) return;
    if (document.getElementById('calendar') || /^#calendar(\?|$)/.test(location.hash)) void load().then(() => {
      try { sessionStorage.removeItem('cal-chunk-reload'); } catch { /* private mode */ }
    }, () => undefined);
  };
  document.body.addEventListener('htmx:afterSwap', check);
  document.body.addEventListener('htmx:load', check);
  addEventListener('hashchange', check);
  check();
}
