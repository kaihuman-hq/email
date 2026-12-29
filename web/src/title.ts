// native-feel P1: the window title names what is on screen (thread subject, else the view), with the
// unread count in front, so the window switcher, history and tabs read like an app's.
import { badgeTitle } from './title-core.ts';

const APP = document.title.replace(/^\(\d+\+?\)\s*/, '') || 'mail';
let count = 0;
let place = '';

const ownText = (h: Element): string =>
  [...h.childNodes].filter((n) => n.nodeType === Node.TEXT_NODE).map((n) => n.textContent ?? '').join('').trim();

function paint(): void {
  const t = badgeTitle(place ? `${place} · ${APP}` : APP, count);
  if (document.title !== t) document.title = t;
}

export function setTitleCount(n: number): void {
  count = n;
  paint();
}

/** Read the place from the screen: the open thread's subject, else the current view. */
export function syncTitle(): void {
  const subject = document.querySelector('#app.has-pane #pane article h1')?.textContent?.trim();
  const view = document.querySelector('#sidebar [aria-current] .label')?.textContent?.trim();
  const head = document.querySelector('#list h1');
  place = subject || view || (head ? ownText(head) : '');
  paint();
}
