// The row ⋯ menu (chunk, loaded on the first ⋯ click): one popover in the shell (`#row-menu`, index.html)
// with the actions that are not on the row (Waiting, Label, To do, Delete in…, read state, spam, all
// actions). It opens under the ⋯ button of a row and keeps that row on the element (`menu.row`); a
// click on an item runs the shared `[data-act]` handler in main.ts with that row, then the menu closes.
import { menuItems, nextItem } from './row-menu-core';

type Menu = HTMLElement & { row?: HTMLElement };
let bound = false;
// A click on ⋯ while open: light dismiss closes the menu on pointerdown, the click must not reopen it.
let closed = { row: null as HTMLElement | null, at: 0 };

const menu = (): Menu | null => document.getElementById('row-menu') as Menu | null;

/** The row may have been morphed away while the menu was open: find it again by thread or stack. */
function live(row: HTMLElement): HTMLElement | null {
  if (row.isConnected) return row;
  const id = row.dataset.thrid;
  const st = row.closest<HTMLElement>('li.stack')?.dataset.stack;
  if (id) return document.querySelector<HTMLElement>(`#list .thread-row[data-thrid="${CSS.escape(id)}"]`);
  if (st) return document.querySelector<HTMLElement>(`#list li.stack[data-stack="${CSS.escape(st)}"] > .stack-head`);
  return null;
}

function bind(m: Menu): void {
  if (bound) return;
  bound = true;
  // Before main.ts sees the click (it listens on document): point the menu at the live row, close it.
  m.addEventListener('click', (e) => {
    if (!(e.target as Element).closest('[data-act]')) return;
    m.row = (m.row && live(m.row)) ?? undefined;
    m.hidePopover();
  });
  // List keys stay out while the menu has focus; arrows move between items, Esc closes (native).
  m.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' || e.key === 'Tab') return;
    e.stopPropagation();
    const items = [...m.querySelectorAll<HTMLElement>('[role=menuitem]:not([hidden]):not(:disabled)')];
    const at = items.indexOf(document.activeElement as HTMLElement);
    const to = nextItem(e.key, at, items.length);
    if (to < 0) return;
    e.preventDefault();
    items[to]?.focus();
  });
  m.addEventListener('toggle', (e) => {
    if ((e as ToggleEvent).newState === 'open') return;
    closed = { row: m.row ?? null, at: performance.now() };
    document.querySelectorAll('.thread-row.menu-open').forEach((r) => r.classList.remove('menu-open'));
  });
}

/** Open the menu for `row`, under (or above, near the bottom) the ⋯ button `at`, or at the pointer
 * for a right click (`ctx`: Done, Delete and Move come first, as in a native context menu). */
export function openMenu(at: HTMLElement | { x: number; y: number }, row: HTMLElement, ctx = false): void {
  const m = menu();
  if (!m) return;
  bind(m);
  if (m.matches(':popover-open')) { const same = m.row === row; m.hidePopover(); if (same) return; }
  else if (closed.row === row && performance.now() - closed.at < 300) return;
  m.row = row;
  const show = menuItems({
    head: row.classList.contains('stack-head'),
    container: row.dataset.container ?? row.closest<HTMLElement>('[data-container]')?.dataset.container ?? '',
    unread: row.classList.contains('unread'),
    ctx,
  });
  m.querySelector<HTMLElement>('hr[data-ctx]')?.toggleAttribute('hidden', !ctx);
  m.querySelectorAll<HTMLButtonElement>('[role=menuitem]').forEach((b) => {
    const s = show[b.dataset.act ?? ''];
    b.hidden = !s;
    b.disabled = s === 'off';
  });
  row.classList.add('menu-open');
  m.showPopover();
  const r = at instanceof HTMLElement ? at.getBoundingClientRect() : { top: at.y, bottom: at.y, right: at.x + m.offsetWidth };
  const h = m.offsetHeight;
  const w = m.offsetWidth;
  const below = r.bottom + 4 + h <= innerHeight - 8;
  m.style.top = `${Math.max(8, below ? r.bottom + 4 : r.top - 4 - h)}px`;
  m.style.left = `${Math.max(8, Math.min(r.right - w, innerWidth - w - 8))}px`;
  m.querySelector<HTMLElement>('[role=menuitem]:not([hidden]):not(:disabled)')?.focus();
}
