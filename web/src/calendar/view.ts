// v21: the calendar (grid, editor, keys, CSS) is its own chunk, loaded on first use: `#calendar`,
// `g k` / the palette, an invite's "Show in calendar". The grid itself lives in `grid.ts`.
import type { Action } from './keys-core.ts';

type Mod = typeof import('./calendar.ts');
let mod: Promise<Mod> | undefined;
const load = (): Promise<Mod> => (mod ??= import('./calendar.ts'));

/** Public: run a palette command, loading the calendar first. */
export function calendarCommand(a: Action | 'connect' | 'disconnect'): void {
  void load().then((m) => m.calendarCommand(a));
}

export function initCalendar(): void {
  const check = () => {
    if (mod) return;
    if (document.getElementById('calendar') || /^#calendar(\?|$)/.test(location.hash)) void load();
  };
  document.body.addEventListener('htmx:afterSwap', check);
  document.body.addEventListener('htmx:load', check);
  addEventListener('hashchange', check);
  check();
}
