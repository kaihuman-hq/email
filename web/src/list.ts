// List state that must survive fragment swaps: cursor row, picked rows, open stacks.
import { leave } from './motion';
import { drawLater } from './later';
import { afterRemoval, restoredCursor } from './cursor-core';
import { rowShown } from './rows-core';
import { otherTab, pickTab } from './overview-tab-core';

const list = () => document.getElementById('list');

/** Rows the cursor can land on: visible thread rows and stack heads (not rows on their way out).
 *  Visibility comes from classes (`rows-core.ts`), not `offsetParent`: no forced layout (fix WP-6). */
export const rows = (): HTMLElement[] =>
  [...(focusedQuad() ?? list() ?? document).querySelectorAll<HTMLElement>('.thread-row')].filter(rowShown);

// Overview grid (`/overview`): four lists on one page. The cursor lives in the focused quadrant;
// each quadrant remembers its own row.
let quadKey = '';
const quadCursor: Record<string, string> = {};
export const quads = (): HTMLElement[] => [...document.querySelectorAll<HTMLElement>('#list .quad:not([hidden])')];
export const focusedQuad = (): HTMLElement | null => document.querySelector<HTMLElement>('#list .quad.focus');
function markQuad(q: HTMLElement): void {
  for (const x of quads()) x.classList.toggle('focus', x === q);
  // Picks belong to one list: actions must not reach rows of a quadrant the cursor left.
  if (quadKey && q.dataset.quad !== quadKey) clearPicks();
  quadKey = q.dataset.quad ?? '';
}
/** Focus a quadrant: the cursor goes to the row it had there, else its first row. */
export function focusQuad(q: HTMLElement | null | undefined): boolean {
  if (!q) return false;
  markQuad(q);
  const r = rows();
  setCursor(r.find((x) => keyOf(x) === quadCursor[quadKey]) ?? r[0] ?? null);
  q.scrollIntoView({ block: 'nearest' });
  return true;
}
// Feed | Records card: two `.quad[data-tab]` sections in one grid cell, one shown. The shown tab
// is remembered per browser and re-applied after every swap or morph (the server sends Feed).
const TAB_KEY = 'overview-tab';
const tabCards = (): HTMLElement[] => [...document.querySelectorAll<HTMLElement>('#list .quad[data-tab]')];
function applyTab(): HTMLElement | null {
  const cards = tabCards();
  let stored: string | null = null;
  try { stored = localStorage.getItem(TAB_KEY); } catch { /* private mode */ }
  const want = pickTab(cards.map((c) => c.dataset.quad ?? ''), stored);
  let shown: HTMLElement | null = null;
  for (const c of cards) {
    const on = c.dataset.quad === want;
    c.hidden = !on;
    if (on) shown = c;
    else c.classList.remove('focus');
  }
  return shown;
}
/** Show the other tab (or `to`) of the Feed | Records card and focus it (key `\\`, tab click). */
export function switchTab(to?: string): boolean {
  const cards = tabCards();
  if (cards.length < 2) return false;
  const cur = cards.find((c) => !c.hidden) ?? cards[0]!;
  const next = to ?? otherTab(cards.map((c) => c.dataset.quad ?? ''), cur.dataset.quad ?? '');
  try { localStorage.setItem(TAB_KEY, next); } catch { /* not remembered */ }
  return focusQuad(applyTab());
}
/** Step through the quadrants in reading order (wraps). */
export function stepQuad(d: number): boolean {
  const q = quads();
  if (!q.length) return false;
  const i = q.indexOf(focusedQuad() as HTMLElement);
  return focusQuad(i < 0 ? q[d > 0 ? 0 : q.length - 1] : q[(i + d + q.length) % q.length]);
}
/** Ctrl+arrow in the 2x2 grid: left/right within the row, up/down between rows. */
export function moveQuad(key: string): boolean {
  const q = quads();
  const i = q.indexOf(focusedQuad() as HTMLElement);
  if (q.length < 4 || i < 0) return stepQuad(key === 'ArrowLeft' || key === 'ArrowUp' ? -1 : 1);
  const to = key === 'ArrowLeft' || key === 'ArrowRight' ? i ^ 1 : (i + 2) % 4;
  return focusQuad(q[to]);
}
export const cursor = (): HTMLElement | null => document.querySelector<HTMLElement>('#list .thread-row.selected');
export const isHead = (r: Element | null): boolean => !!r?.classList.contains('stack-head');
export const stackOf = (r: Element | null): HTMLElement | null => r?.closest<HTMLElement>('li.stack') ?? null;
const keyOf = (r: HTMLElement): string => (isHead(r) ? `stack:${stackOf(r)?.dataset.stack ?? ''}` : (r.dataset.thrid ?? ''));

const picked = new Set<string>();
const openStacks = new Set<string>();
let cursorKey = '';
let cursorIndex = 0;
let lastOrder: string[] = []; // row keys when the cursor last moved (to find the next row after a refresh)
let anchor: HTMLElement | null = null;
// Picks made before the current range started: a range shrinks back to these.
let base = new Set<string>();

/** ARIA for the listbox (v20 A1): the option of the cursor row is selected and active. */
function paintAria(row: HTMLElement | null): void {
  document.querySelectorAll('#list [role=option][aria-selected=true]').forEach((o) => o.setAttribute('aria-selected', 'false'));
  const opt = row?.matches('[role=option]') ? row : (row?.closest<HTMLElement>('[role=option]') ?? null);
  opt?.setAttribute('aria-selected', 'true');
  const box = document.getElementById('threads');
  if (!box) return;
  if (opt?.id) box.setAttribute('aria-activedescendant', opt.id);
  else box.removeAttribute('aria-activedescendant');
}

let scrollLater = false;
/** The list is shown again (reader closed): bring the cursor into view if it moved meanwhile. */
export function flushScroll(): void {
  if (!scrollLater) return;
  scrollLater = false;
  cursor()?.scrollIntoView({ block: 'nearest' });
}

export function setCursor(row: HTMLElement | null, scroll = true): void {
  document.querySelectorAll('#list .thread-row.selected').forEach((r) => r.classList.remove('selected'));
  // A class, not `.screener-row:has(.selected)`: that rule restyled the whole list on every move.
  document.querySelectorAll('#list .screener-row.cur').forEach((r) => r.classList.remove('cur'));
  paintAria(row);
  if (!row) return;
  row.classList.add('selected');
  row.closest('.screener-row')?.classList.add('cur');
  cursorKey = keyOf(row);
  const quad = row.closest<HTMLElement>('.quad');
  if (quad) {
    if (!quad.classList.contains('focus')) markQuad(quad);
    quadCursor[quadKey] = cursorKey;
  }
  const all = rows();
  lastOrder = all.map(keyOf);
  cursorIndex = Math.max(0, all.indexOf(row));
  // While a thread is open the list is hidden (content-visibility): scroll once it shows again.
  if (scroll) {
    if (document.getElementById('app')?.classList.contains('has-pane')) scrollLater = true;
    else row.scrollIntoView({ block: 'nearest' });
  }
  document.dispatchEvent(new CustomEvent('cursor-change', { detail: row }));
}

/** Move the cursor; `threadsOnly` skips stack heads (used while a thread is open). */
export function move(d: number, threadsOnly = false): HTMLElement | null {
  const r = threadsOnly ? rows().filter((x) => !isHead(x)) : rows();
  if (!r.length) return null;
  const i = r.indexOf(cursor() as HTMLElement);
  const n = r[Math.min(r.length - 1, Math.max(0, i < 0 ? (d > 0 ? 0 : r.length - 1) : i + d))]!;
  setCursor(n);
  return n;
}

export function toggleStack(li: HTMLElement | null, open?: boolean): void {
  const key = li?.dataset.stack;
  if (!li || !key) return;
  const on = open ?? !li.classList.contains('open');
  li.classList.toggle('open', on);
  if (on) openStacks.add(key);
  else openStacks.delete(key);
  const head = li.querySelector('.stack-head');
  // In the listbox the head is an option (no aria-expanded there): the state is `data-expanded`.
  head?.setAttribute(head.getAttribute('role') === 'option' ? 'data-expanded' : 'aria-expanded', String(on));
  const btn = head?.querySelector<HTMLElement>('[data-act=toggle]');
  if (btn) btn.title = on ? 'Collapse (←)' : 'Expand (→)';
  // A cursor on a row that just got hidden moves up to the stack head.
  const c = cursor();
  if (!on && c && !rowShown(c) && head) setCursor(head as HTMLElement);
}

const LIVE = '.stack-items li:not(.leaving) .thread-row';
export const members = (row: HTMLElement): HTMLElement[] =>
  isHead(row) ? [...(stackOf(row)?.querySelectorAll<HTMLElement>(LIVE) ?? [])] : [row];

function paintPicks(): void {
  const l = list();
  if (!l) return;
  l.querySelectorAll<HTMLElement>('.thread-row[data-thrid]').forEach((r) => r.classList.toggle('picked', picked.has(r.dataset.thrid!)));
  l.querySelectorAll<HTMLElement>('.stack-head').forEach((h) => {
    const m = members(h);
    h.classList.toggle('picked', m.length > 0 && m.every((r) => picked.has(r.dataset.thrid!)));
  });
  l.classList.toggle('picking', picked.size > 0);
  const bar = document.getElementById('selbar');
  if (bar) {
    bar.hidden = picked.size === 0;
    document.getElementById('app')?.classList.toggle('picking-on', picked.size > 0);
    const s = bar.querySelector('strong');
    if (s) s.textContent = `${picked.size} selected`;
    const all = bar.querySelector<HTMLElement>('[data-act=pick-all]');
    all?.setAttribute('aria-pressed', String(picked.size > 0 && pickable().every((r) => picked.has(r.dataset.thrid!))));
  }
}

/** Toggle a row (a stack head toggles all its members); `range` extends from the last picked row. */
export function togglePick(row: HTMLElement, range = false): void {
  if (row.closest('.screener')) {
    row.closest('li')?.querySelector<HTMLInputElement>('input.pick')?.click();
    return;
  }
  let set = members(row);
  if (range && anchor && anchor.isConnected) {
    const r = rows();
    const [a, b] = [r.indexOf(anchor), r.indexOf(row)].sort((x, y) => x - y) as [number, number];
    if (a >= 0) set = r.slice(a, b + 1).flatMap(members);
  }
  const on = range || !set.every((r) => picked.has(r.dataset.thrid!));
  for (const r of set) {
    const id = r.dataset.thrid;
    if (!id) continue;
    if (on) picked.add(id);
    else picked.delete(id);
  }
  anchor = row;
  base = new Set(picked);
  paintPicks();
}

/** Shift+↓/↑ (Shift+J/K): move the cursor and pick the range from the anchor to it. */
export function extendPick(d: number): void {
  const c = cursor();
  if (!c || c.closest('.screener')) return;
  const r = rows();
  if (!anchor || !anchor.isConnected || !r.includes(anchor)) {
    anchor = c;
    base = new Set(picked);
  }
  const next = move(d);
  if (!next) return;
  const [a, b] = [r.indexOf(anchor), r.indexOf(next)].sort((x, y) => x - y) as [number, number];
  picked.clear();
  base.forEach((id) => picked.add(id));
  for (const row of r.slice(a, b + 1).flatMap(members)) if (row.dataset.thrid) picked.add(row.dataset.thrid);
  paintPicks();
}

const pickable = (): HTMLElement[] => [...document.querySelectorAll<HTMLElement>('#list :is(#threads:not(.screener), .quad.focus .quad-list) .thread-row[data-thrid]')];

/** Select the read (`* r`) or unread (`* u`) rows of the list, replacing the selection (Gmail). */
export function pickRead(read: boolean): void {
  picked.clear();
  for (const r of pickable()) if (r.classList.contains('unread') !== read) picked.add(r.dataset.thrid!);
  base = new Set(picked);
  paintPicks();
}

/** Select every row of the list (Ctrl/⌘+A, `* a`); `toggle`: when all already are, clear instead. */
export function pickAll(toggle = false): void {
  const all = pickable();
  if (toggle && all.length && all.every((r) => picked.has(r.dataset.thrid!))) {
    clearPicks();
    return;
  }
  all.forEach((r) => picked.add(r.dataset.thrid!));
  base = new Set(picked);
  paintPicks();
}

export const pickedCount = (): number => picked.size;
export const pickedIds = (): string[] => [...picked];

export function clearPicks(): boolean {
  if (!picked.size) return false;
  picked.clear();
  base.clear();
  anchor = null;
  paintPicks();
  return true;
}

export interface Target { id: string; from: string }

/** What an action applies to: picked rows, else the cursor row (all members for a stack head). */
export function targets(row?: HTMLElement | null): { items: Target[]; rows: HTMLElement[] } {
  const l = list();
  let rs: HTMLElement[] = [];
  if (row) rs = members(row);
  else if (picked.size && l) rs = [...l.querySelectorAll<HTMLElement>('.thread-row[data-thrid]')].filter((r) => picked.has(r.dataset.thrid!));
  else {
    const c = cursor();
    if (c) rs = members(c);
  }
  const fallback = l?.querySelector<HTMLElement>('#threads')?.dataset.container ?? '';
  return { rows: rs, items: rs.map((r) => ({ id: r.dataset.thrid!, from: r.dataset.container ?? fallback })) };
}

/** Optimistically drop rows (and stacks left empty), keeping the cursor near where it was. */
export function removeRows(rs: HTMLElement[]): void {
  const before = rows();
  const c = cursor();
  // A stack head goes with its last members; its members go with it.
  const gone = new Set<HTMLElement>(rs);
  for (const r of before) if (isHead(r) && members(r).every((m) => gone.has(m))) gone.add(r);
  for (const r of [...gone]) if (isHead(r)) members(r).forEach((m) => gone.add(m));
  const nextKey = afterRemoval(before.map(keyOf), c ? keyOf(c) : null, new Set([...gone].map(keyOf)));
  const next = before.find((r) => keyOf(r) === nextKey) ?? null;
  if (c && gone.has(c)) lastRemoved = keyOf(c);
  for (const r of gone) if (r.dataset.thrid && !isHead(r) && !r.closest('.quad')) removedRows.add(r.dataset.thrid);
  for (const r of rs) {
    if (r.dataset.thrid) picked.delete(r.dataset.thrid);
    const st = stackOf(r);
    const li = r.closest('li');
    if (li) leave(li);
    if (st && !st.querySelector(LIVE)) leave(st);
    else if (st) {
      const n = st.querySelector('.stack-n');
      if (n) n.textContent = String(st.querySelectorAll(LIVE).length);
    }
  }
  paintPicks();
  // A surviving cursor stays put (no scroll back to it: the click may have been far below).
  if (c && next === c && !gone.has(c)) return;
  setCursor(next?.isConnected && !next.closest('.leaving') ? next : (rows()[0] ?? null));
}

/** v23: thread rows removed by own actions since the last list swap. An offset tail (search)
 * subtracts their count and drops the rows it repeats (fix WP-1: a removal that keeps the
 * thread in the list, or an undo, then repeats nothing); keyset tails ignore them. */
const removedRows = new Set<string>();
export const removedSinceRefresh = (): number => removedRows.size;
export const removedIds = (): ReadonlySet<string> => removedRows;
export function resetRemoved(): void { removedRows.clear(); }

/** The row the cursor was on when it was removed: undo (`z`) puts the cursor back there. */
let lastRemoved = '';
let wanted = '';
let wantedUntil = 0;
/** Undo was run: the next list refresh that brings `lastRemoved` back selects it. */
export function cursorToRestored(): void {
  wanted = lastRemoved;
  wantedUntil = Date.now() + 8000;
}

/** Re-apply state after the list fragment was swapped. `fresh` = another view: start at the top. */
let topSet = false;
/** The list was scrolled to the top before a view swap (main.ts `dropRows`): `restore` skips that. */
export const atTop = (): void => { topSet = true; };

/** A waiting template holds the cursor to restore, a pick or an open stack. */
function needsLater(l: HTMLElement): boolean {
  const keys = [wanted, cursorKey, ...picked].filter(Boolean);
  return [...l.querySelectorAll<HTMLTemplateElement>('template[data-later]')].some((t) =>
    keys.some((k) => k.startsWith('stack:')
      ? t.content.querySelector(`li.stack[data-stack="${CSS.escape(k.slice(6))}"]`)
      : t.content.querySelector(`.thread-row[data-thrid="${CSS.escape(k)}"]`))
    || [...openStacks].some((k) => t.content.querySelector(`li.stack[data-stack="${CSS.escape(k)}"]`)));
}

export function restore(fresh: boolean): void {
  const l = list();
  if (!l) return;
  if (fresh) {
    picked.clear();
    base.clear();
    anchor = null;
    cursorKey = '';
    cursorIndex = 0;
    lastOrder = [];
    // fix WP-6: after `atTop()` the old rows were dropped at scroll 0; setting it again here would
    // force a layout of all new rows.
    if (!topSet) l.scrollTop = 0;
  }
  topSet = false;
  // Overview: back in the quadrant that had the cursor, else the first one with mail.
  applyTab();
  const q = quads();
  if (q.length && !focusedQuad()) {
    const first = q.find((x) => x.dataset.quad === quadKey) ?? q.find((x) => x.querySelector('.thread-row')) ?? q[0]!;
    markQuad(first);
    if (fresh) cursorKey = quadCursor[quadKey] ?? '';
  }
  // Rows after the fold wait in templates (`later.ts`): draw them now when the cursor to restore
  // or an open stack is among them.
  if (l.querySelector('template[data-later]') && needsLater(l)) drawLater(l);
  l.querySelectorAll<HTMLElement>('li.stack').forEach((s) => {
    if (s.dataset.stack && openStacks.has(s.dataset.stack)) toggleStack(s, true);
  });
  const present = new Set([...l.querySelectorAll<HTMLElement>('.thread-row[data-thrid]')].map((r) => r.dataset.thrid!));
  for (const id of [...picked]) if (!present.has(id)) picked.delete(id);
  paintPicks();
  const r = rows();
  const keys = r.map(keyOf);
  if (wanted && Date.now() > wantedUntil) wanted = '';
  let key = restoredCursor(keys, wanted, cursorKey || null);
  if (key === wanted && wanted) wanted = '';
  // The refresh dropped the cursor row (or there was none): next row after it in the old order, else row 1.
  if (!key || !keys.includes(key)) {
    const old = lastOrder;
    const gone = new Set(old.filter((k) => !keys.includes(k)));
    key = afterRemoval(old, key, gone);
    if (!key || !keys.includes(key)) key = keys[Math.min(cursorIndex, keys.length - 1)] ?? null;
  }
  setCursor(r.find((x) => keyOf(x) === key) ?? null, false);
  // A new view: the listbox takes focus (unless a field has it), so arrow keys and a screen reader start there.
  if (fresh) {
    const box = document.getElementById('threads');
    const a = document.activeElement;
    if (box && (!a || a === document.body || a.closest('#sidebar, nav')) && !(a instanceof HTMLInputElement)) box.focus({ preventScroll: true });
  }
}
