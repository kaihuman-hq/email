// Rows drawn after the first paint (native-feel): lists send the rows after their fold, and the
// Overview the rows after each card's fold, in `<template data-later>` (`server/src/web/templates.rs`,
// `overview.rs`). A template's rows are parsed but get no style, layout or htmx processing until
// they are put in the page. A list draws them right after it is on screen, or at once when a key,
// a click or a refresh needs every row. An Overview card draws them only when it needs them: it is
// not filled by its first rows, or it is scrolled, clicked or moved in with keys.
import { localizeTimes } from './time';

/** Put the waiting rows of `root` into the page now. */
export function drawLater(root: ParentNode): void {
  const ts = root.querySelectorAll<HTMLTemplateElement>('template[data-later]');
  for (const t of ts) { localizeTimes(t.content); t.replaceWith(t.content); }
}

let pending = false;
/** After a swap into the list: draw its waiting rows once the frame with the view is painted. */
export function drawAfterPaint(): void {
  if (pending || !document.querySelector('#list template[data-later]')) return;
  pending = true;
  requestAnimationFrame(() => setTimeout(() => {
    pending = false;
    const list = document.getElementById('list');
    if (!list) return;
    if (list.querySelector('.quad')) laterHooks.paint(list);
    else drawLater(list);
  }, 0));
}

/** Keys and clicks act on every row (j at the fold, a pick, a tab): draw them first. In the
 * Overview only the card they act on: the one under the pointer or wheel, the one with the cursor
 * for keys, and every card for the keys that move between cards. */
export function initLater(): void {
  const now = (e: Event) => {
    const list = document.getElementById('list');
    if (!list?.querySelector('template[data-later]')) return;
    if (list.querySelector('.quad')) laterHooks.act(list, e);
    else drawLater(list);
  };
  document.addEventListener('keydown', now, true);
  document.addEventListener('pointerdown', now, true);
  document.addEventListener('wheel', now, { capture: true, passive: true });
  document.addEventListener('scroll', now, { capture: true, passive: true });
}

/** Before a morph: rows waiting in templates take part (both sides drawn); returns a fix-up to run
 * after it. `later-cards.ts` (late chunk) keeps the Overview cards' templates instead. */
export const laterHooks = {
  /** An Overview on screen: which cards draw now (all, until `later-cards.ts` is loaded). */
  paint: (list: HTMLElement): void => drawLater(list),
  act: (list: HTMLElement, _e: Event): void => drawLater(list),
  prep: (target: Element, fragment: DocumentFragment): (() => void) => { drawLater(target); drawLater(fragment); return () => undefined; },
};
