// v21 WP-D (phone): bottom tab bar, the sidebar as a "More" bottom sheet (`#sidebar.sheet`), the compose
// button (FAB, `#fab` in index.html), row swipes (right = Done, left = snooze) and reader advance on touch.
// Rules of the swipe are pure in `swipe-core.ts`; actions go through the same functions as the keys,
// so undo, retry and restore work unchanged.
import { archive, armAdvance, closeReader } from './islands/actions';
import { snoozePicker } from './islands/state';
import { setCursor } from './list';
import { axisLock, decide, eligible, type Axis } from './swipe-core';

const $ = (id: string) => document.getElementById(id);
const phone = () => matchMedia('(max-width: 720px)').matches;

// ── More sheet ──────────────────────────────────────────────────────────────────────────────────
let sheetOpen = false;
const moreBtn = () => document.querySelector<HTMLElement>('#tabbar [data-tab="more"]');

function setSheet(open: boolean): void {
  const side = $('sidebar');
  if (!side || open === sheetOpen) return;
  sheetOpen = open;
  side.classList.toggle('sheet', open);
  $('app')?.classList.toggle('sheet-open', open);
  const back = $('sheet-backdrop');
  if (back) back.hidden = !open;
  moreBtn()?.setAttribute('aria-expanded', String(open));
  for (const id of ['bar', 'main', 'tabbar']) {
    if (open) $(id)?.setAttribute('inert', '');
    else $(id)?.removeAttribute('inert');
  }
  if (open) {
    side.setAttribute('role', 'dialog');
    side.setAttribute('aria-modal', 'true');
    side.setAttribute('aria-label', 'More');
    side.scrollTop = 0;
    side.querySelector<HTMLElement>('a[hx-get], a[href], button')?.focus({ preventScroll: true });
  } else {
    side.removeAttribute('role');
    side.removeAttribute('aria-modal');
    side.removeAttribute('aria-label');
    if (side.contains(document.activeElement)) moreBtn()?.focus({ preventScroll: true });
  }
}
export const closeSheet = (): void => setSheet(false);

// ── Tab bar: current list and unread counts ─────────────────────────────────────────────────────
function syncTabs(): void {
  const cur = document.querySelector('#sidebar [hx-target="#list"][aria-current]')?.getAttribute('hx-get') ?? null;
  let inTabs = false;
  document.querySelectorAll<HTMLElement>('#tabbar a[hx-get]').forEach((a) => {
    const on = cur !== null && a.getAttribute('hx-get') === cur;
    inTabs ||= on;
    if (on) a.setAttribute('aria-current', 'page');
    else a.removeAttribute('aria-current');
    const c = a.dataset.tab;
    const n = c ? document.querySelector(`#sidebar .container-link[data-container="${CSS.escape(c)}"] .count-unread`)?.textContent?.trim() : '';
    const badge = a.querySelector<HTMLElement>('.tab-n');
    if (badge) { badge.textContent = n ?? ''; badge.hidden = !n; }
  });
  // Another list (label, To do, Calendar …) is current: More shows it is "where you are".
  moreBtn()?.toggleAttribute('data-active', cur !== null && !inTabs);
}

// ── Swipe ───────────────────────────────────────────────────────────────────────────────────────
interface Gesture { id: number; row: HTMLElement; x: number; y: number; t: number; width: number; axis: Axis; dx: number }
let g: Gesture | null = null;
let swallowClick = 0; // a swipe ends in a click on the row: it must not open the thread

const rowInfo = (row: HTMLElement) => ({
  thrid: row.dataset.thrid ?? '',
  screener: !!row.closest('.screener'),
  stackHead: row.classList.contains('stack-head'),
  picking: !!document.querySelector('#list.picking, #list .thread-row.picked'),
});

function paint(row: HTMLElement, dx: number): void {
  row.style.setProperty('--dx', `${dx}px`);
  row.style.setProperty('--sx', `${Math.abs(dx)}px`);
  const dir = dx > 0 ? 'done' : 'snooze';
  if (Math.abs(dx) > 48) row.dataset.swipe = dir;
  else delete row.dataset.swipe;
  row.dataset.swipeDir = dir;
}

function reset(row: HTMLElement, animate = true): void {
  if (!animate) {
    row.classList.remove('swiping', 'swipe-back', 'swipe-out');
    row.style.removeProperty('--dx');
    row.style.removeProperty('--sx');
    delete row.dataset.swipe;
    delete row.dataset.swipeDir;
    return;
  }
  row.classList.add('swipe-back');
  paint(row, 0);
  setTimeout(() => reset(row, false), 220);
}

function onDown(e: PointerEvent): void {
  if (e.pointerType !== 'touch' || !e.isPrimary || g) return;
  const t = e.target as Element;
  const row = t.closest<HTMLElement>('#list .thread-row');
  if (!row || t.closest('[data-act], input, select, textarea, button') || !eligible(rowInfo(row))) return;
  g = { id: e.pointerId, row, x: e.clientX, y: e.clientY, t: e.timeStamp, width: row.clientWidth, axis: null, dx: 0 };
}

function onMove(e: PointerEvent): void {
  if (!g || e.pointerId !== g.id) return;
  const dx = e.clientX - g.x;
  const dy = e.clientY - g.y;
  if (g.axis === null) {
    g.axis = axisLock(dx, dy);
    if (g.axis === 'y') { g = null; return; } // scroll wins
    if (g.axis === 'x') {
      try { g.row.setPointerCapture(g.id); } catch { /* the row left the page */ }
      g.row.classList.remove('swipe-back');
      g.row.classList.add('swiping');
    }
  }
  if (g.axis !== 'x') return;
  e.preventDefault();
  g.dx = dx;
  paint(g.row, dx);
}

function onUp(e: PointerEvent): void {
  if (!g || e.pointerId !== g.id) return;
  const { row, axis, width } = g;
  const dx = e.clientX - g.x;
  const dy = e.clientY - g.y;
  const dt = e.timeStamp - g.t;
  g = null;
  if (axis !== 'x') return;
  swallowClick = Date.now();
  const out = e.type === 'pointercancel' ? 'cancel' : decide({ dx, dy, dt, width, axis });
  if (out === 'done') {
    row.classList.add('swipe-out');
    paint(row, width);
    setCursor(row, false);
    setTimeout(() => {
      archive(row);
      // The row is gone (or comes back on undo as a fresh element); a kept one must not stay shifted.
      setTimeout(() => { if (row.isConnected) reset(row, false); }, 600);
    }, 140);
  } else if (out === 'snooze') {
    reset(row);
    setCursor(row, false);
    snoozePicker();
  } else reset(row);
}

// ── Init ────────────────────────────────────────────────────────────────────────────────────────
let lastPointer = '';

export function initTouch(): void {
  document.addEventListener('pointerdown', (e) => { lastPointer = e.pointerType; }, { capture: true, passive: true });

  // Tabs: like the sidebar links (main.ts handles only `#sidebar`): leave the reader, the request is htmx's.
  document.addEventListener('click', (e) => {
    const el = e.target as Element;
    if (Date.now() - swallowClick < 400 && el.closest('#list .thread-row')) {
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    if (el.closest('#tabbar [data-tab="more"]')) { setSheet(!sheetOpen); return; }
    if (el.closest('#sheet-backdrop')) { setSheet(false); return; }
    const tab = el.closest<HTMLElement>('#tabbar a[hx-get]');
    if (tab) { tab.blur(); setSheet(false); closeReader(); return; }
    // Navigation from the sheet closes it (links; compose and other pane buttons too, not the theme toggle).
    if (sheetOpen && el.closest('#sidebar a, #sidebar button[hx-get]')) setSheet(false);
    // Reader on touch: Done / Delete open the next conversation by `pref:advance`, like `e` / `#`.
    if (lastPointer === 'touch' && el.closest('#pane .toolbar :is([data-act="done"], [data-act="trash"])')) armAdvance();
  }, { capture: true });

  addEventListener('keydown', (e) => {
    if (sheetOpen && e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      setSheet(false);
    }
  }, { capture: true });
  // Leaving the phone layout (rotation, resize) closes the sheet.
  matchMedia('(max-width: 720px)').addEventListener('change', () => { if (!phone()) setSheet(false); });

  document.body.addEventListener('htmx:afterSettle', (e) => {
    const t = (e as CustomEvent).detail?.target as Element | undefined;
    // A sidebar refresh (morph) while the sheet is open keeps it open.
    if (t?.id === 'sidebar' && sheetOpen) t.classList.add('sheet');
    syncTabs();
  });

  const list = $('list');
  list?.addEventListener('pointerdown', onDown, { passive: true });
  list?.addEventListener('pointermove', onMove);
  list?.addEventListener('pointerup', onUp);
  list?.addEventListener('pointercancel', onUp);
}
