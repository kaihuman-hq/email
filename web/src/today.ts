// Today view: sends the browser's time zone (the server has none) and refreshes on calendar changes.
import { isTodayPath, stripTzo, withTzo } from './today-core';

export function initToday(): void {
  document.addEventListener('htmx:configRequest', (e) => {
    const d = (e as CustomEvent).detail as { verb: string; path: string; parameters: Record<string, string> };
    if (d.verb === 'get' && isTodayPath(d.path)) {
      d.path = stripTzo(d.path);
      withTzo(d.parameters, new Date().getTimezoneOffset());
    }
  });
  window.addEventListener('cal-remote', () => {
    if (document.querySelector('#list .overview.today')) document.body.dispatchEvent(new CustomEvent('list-stale', { bubbles: true }));
  });
}
