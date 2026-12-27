// Rows drawn after the first paint (native-feel): the Overview sends the rows below each card's
// fold in `<template data-later>` (`server/src/web/overview.rs`). A template's rows are parsed
// but get no style, layout or htmx processing until they are put in the page: right after the
// view is on screen, or at once when a key, a click or a refresh needs every row.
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
    if (list) drawLater(list);
  }, 0));
}

/** Keys and clicks act on every row (j at the fold, a pick, a tab): draw them first. */
export function initLater(): void {
  const now = () => {
    const list = document.getElementById('list');
    if (list?.querySelector('template[data-later]')) drawLater(list);
  };
  document.addEventListener('keydown', now, true);
  document.addEventListener('pointerdown', now, true);
  document.addEventListener('wheel', now, { capture: true, passive: true });
  document.addEventListener('scroll', now, { capture: true, passive: true });
}
