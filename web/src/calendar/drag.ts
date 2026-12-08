// Pointer editing (r2 D5): drag on empty space = create, drag a block = move (month: whole days), bottom edge =
// resize; 15 min snap; Esc cancels. Off on phones (<= 720px) and when read only. Optimistic, see `actions.ts`.
import { displayTz, saveChange, writable } from './actions.ts';
import { openFromDrag, slotDraft } from './create.ts';
import { movePatch, resizePatch } from './edit-core.ts';
import { store } from './store.ts';
import type { CalEvent } from './types.ts';

type Mode = 'create' | 'move' | 'resize' | 'month';
interface Drag {
  mode: Mode;
  x0: number;
  y0: number;
  started: boolean;
  day0: string;
  min0: number;
  ev: CalEvent | null;
  el: HTMLElement | null;
  day: string;
  min: number;
  ghost: HTMLElement | null;
}

const SNAP = 15;
const EDGE = 6;
let drag: Drag | null = null;
/** Set on a drag's pointerup / Esc; the click that follows is swallowed, then it clears itself. */
let swallowClick = false;
const swallowNext = (): void => { swallowClick = true; setTimeout(() => { swallowClick = false; }, 0); };

const phone = (): boolean => matchMedia('(max-width: 720px)').matches;
const snap = (m: number): number => Math.round(m / SNAP) * SNAP;
const dayDiff = (a: string, b: string): number => Math.round((Date.parse(`${b}T00:00:00Z`) - Date.parse(`${a}T00:00:00Z`)) / 86_400_000);

function minutesAt(col: HTMLElement, y: number): number {
  const r = col.getBoundingClientRect();
  return Math.min(1440, Math.max(0, ((y - r.top) / r.height) * 1440));
}

function colAt(x: number, y: number, sel: string): HTMLElement | null {
  for (const e of document.elementsFromPoint(x, y)) {
    const c = (e as HTMLElement).closest<HTMLElement>(sel);
    if (c) return c;
  }
  return null;
}

function ghostIn(col: HTMLElement, s: number, e: number, label: string): HTMLElement {
  let g = drag?.ghost;
  if (!g) {
    g = document.createElement('div');
    g.className = 'cal-ev ghost dragging';
    g.setAttribute('aria-hidden', 'true');
    g.append(Object.assign(document.createElement('span'), { className: 't' }), Object.assign(document.createElement('span'), { className: 'tm' }));
    if (drag) drag.ghost = g;
  }
  if (g.parentElement !== col) col.append(g);
  for (const [k, v] of Object.entries({ '--s': s, '--d': Math.max(SNAP, e - s), '--c': 0, '--n': 1, '--w': 1 })) g.style.setProperty(k, String(v));
  const hm = (m: number): string => `${String(Math.floor((m % 1440) / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`;
  (g.firstChild as HTMLElement).textContent = label;
  (g.lastChild as HTMLElement).textContent = `${hm(s)} – ${hm(e)}`;
  return g;
}

function evMinutes(ev: CalEvent): { s: number; e: number } {
  const d = new Date(ev.start_ts * 1000);
  const s = d.getHours() * 60 + d.getMinutes();
  return { s, e: s + Math.round((ev.end_ts - ev.start_ts) / 60) };
}

function onDown(e: PointerEvent): void {
  swallowClick = false;
  if (e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || phone() || !writable()) return;
  const t = e.target as HTMLElement;
  if (!t.closest('#calendar .cal-body') || t.closest('.cal-more, button, a, input')) return;
  const block = t.closest<HTMLElement>('.cal-col .cal-ev[data-ev]');
  const chip = t.closest<HTMLElement>('.cal-month [data-ev]');
  const col = t.closest<HTMLElement>('.cal-col[data-day]');
  const base = { x0: e.clientX, y0: e.clientY, started: false, ghost: null };
  if (chip) {
    const ev = store.byId(chip.dataset.ev!);
    const cell = chip.closest<HTMLElement>('[data-day]');
    if (!ev || !ev.is_organizer || !cell) return;
    drag = { ...base, mode: 'month', ev, el: chip, day0: cell.dataset.day!, min0: 0, day: cell.dataset.day!, min: 0 };
  } else if (block && col) {
    const ev = store.byId(block.dataset.ev!);
    if (!ev || !ev.is_organizer || block.classList.contains('ghost')) return;
    const r = block.getBoundingClientRect();
    const resize = r.bottom - e.clientY <= EDGE && !block.classList.contains('cont-bot');
    const m = minutesAt(col, e.clientY);
    drag = { ...base, mode: resize ? 'resize' : 'move', ev, el: block, day0: col.dataset.day!, min0: m, day: col.dataset.day!, min: m };
  } else if (col) {
    const m = snap(minutesAt(col, e.clientY) - SNAP / 2);
    drag = { ...base, mode: 'create', ev: null, el: null, day0: col.dataset.day!, min0: m, day: col.dataset.day!, min: m };
  } else return;
}

function onMove(e: PointerEvent): void {
  const d = drag;
  if (!d) return;
  if (!d.started) {
    if (Math.hypot(e.clientX - d.x0, e.clientY - d.y0) < 5) return;
    d.started = true;
    document.documentElement.classList.add('cal-dragging');
    d.el?.classList.add('drag-src');
  }
  e.preventDefault();
  if (d.mode === 'month') {
    const cell = colAt(e.clientX, e.clientY, '.cal-month [data-day]');
    document.querySelectorAll('.cal-cell.drop').forEach((c) => c.classList.remove('drop'));
    if (cell) { cell.classList.add('drop'); d.day = cell.dataset.day!; }
    return;
  }
  const col = d.mode === 'move' ? colAt(e.clientX, e.clientY, '.cal-col[data-day]') : document.querySelector<HTMLElement>(`#calendar .cal-col[data-day="${d.day0}"]`);
  if (!col) return;
  d.day = col.dataset.day!;
  d.min = minutesAt(col, e.clientY);
  if (d.mode === 'create') {
    const a = Math.min(d.min0, snap(d.min));
    const b = Math.max(d.min0 + SNAP, snap(d.min));
    ghostIn(col, a, b, 'New event');
  } else if (d.mode === 'move' && d.ev) {
    const { s, e: en } = evMinutes(d.ev);
    const delta = snap(d.min - d.min0);
    ghostIn(col, s + delta, en + delta, d.ev.summary || '(no title)');
  } else if (d.mode === 'resize' && d.ev) {
    const { s } = evMinutes(d.ev);
    ghostIn(col, s, Math.max(s + SNAP, snap(d.min)), d.ev.summary || '(no title)');
  }
}

function cleanup(): void {
  const d = drag;
  drag = null;
  document.documentElement.classList.remove('cal-dragging');
  d?.el?.classList.remove('drag-src');
  d?.ghost?.remove();
  document.querySelectorAll('.cal-cell.drop').forEach((c) => c.classList.remove('drop'));
}

function onUp(e: PointerEvent): void {
  const d = drag;
  if (!d) return;
  if (!d.started) { drag = null; return; }
  swallowNext();
  const anchor = d.ghost;
  const ghostRect = anchor?.getBoundingClientRect();
  cleanup();
  void e;
  if (d.mode === 'create') {
    const a = Math.min(d.min0, snap(d.min));
    const b = Math.max(d.min0 + SNAP, snap(d.min));
    const fake = ghostRect ? { getBoundingClientRect: () => ghostRect } as unknown as Element : null;
    openFromDrag(slotDraft(d.day0, a, b), fake);
    return;
  }
  const ev = d.ev!;
  if (d.mode === 'month') {
    const days = dayDiff(d.day0, d.day);
    if (days) void commit(ev, days * 1440);
    return;
  }
  if (d.mode === 'move') {
    const delta = dayDiff(d.day0, d.day) * 1440 + snap(d.min - d.min0);
    if (delta) void commit(ev, delta);
    return;
  }
  const { s } = evMinutes(ev);
  const end = Math.max(s + SNAP, snap(d.min));
  const newEnd = ev.start_ts + (end - s) * 60;
  if (newEnd !== ev.end_ts) void saveChange(ev, resizePatch(ev, newEnd, displayTz), { end_ts: newEnd });
}

function commit(ev: CalEvent, deltaMin: number): Promise<boolean> {
  const opt: Partial<CalEvent> = { start_ts: ev.start_ts + deltaMin * 60, end_ts: ev.end_ts + deltaMin * 60 };
  if (ev.all_day && ev.start_date && ev.end_date) {
    const shift = (s: string): string => new Date(Date.parse(`${s}T00:00:00Z`) + Math.round(deltaMin / 1440) * 86_400_000).toISOString().slice(0, 10);
    opt.start_date = shift(ev.start_date);
    opt.end_date = shift(ev.end_date);
  }
  return saveChange(ev, movePatch(ev, deltaMin, displayTz), opt);
}

export function initDrag(): void {
  document.addEventListener('pointerdown', onDown);
  document.addEventListener('pointermove', onMove, { passive: false });
  document.addEventListener('pointerup', onUp);
  document.addEventListener('pointercancel', () => { if (drag) cleanup(); });
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && drag?.started) { e.preventDefault(); e.stopPropagation(); swallowClick = true; cleanup(); }
    else if (e.key === 'Escape' && drag) drag = null;
  }, true);
  // The click that ends a drag must not select a slot / open a popover.
  document.addEventListener('click', (e) => {
    if (swallowClick && (e.target as Element).closest?.('#calendar')) { swallowClick = false; e.stopPropagation(); e.preventDefault(); }
  }, true);
}
