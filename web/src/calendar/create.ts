// Quick create (r2 D5): popover after a click / drag on empty space or `c` (title + parsed time line, Enter saves,
// "More options" / Tab / Ctrl/⌘ E opens the editor), and the toolbar quick-add field (`q`) with a live preview and
// a ghost block in the grid.
import { displayTz, saveNew, writable } from './actions.ts';
import type { Draft } from './edit-core.ts';
import { openEditor } from './editor.ts';
import { parseEvent, previewLine } from './quickadd-core.ts';

const pad = (n: number): string => String(n).padStart(2, '0');
const wall = (day: string, min: number): string => {
  const d = new Date(`${day}T00:00:00Z`);
  d.setUTCMinutes(min);
  return `${d.toISOString().slice(0, 10)}T${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}`;
};
const nextDay = (day: string): string => new Date(Date.parse(`${day}T00:00:00Z`) + 86_400_000).toISOString().slice(0, 10);

export function slotDraft(day: string, minutes: number | null, endMinutes?: number): Draft {
  const allDay = minutes === null;
  return {
    summary: '', allDay, tz: displayTz, location: '', description: '', attendees: [], rrule: [], meet: false,
    start: allDay ? day : wall(day, minutes),
    end: allDay ? nextDay(day) : wall(day, endMinutes ?? minutes + 60),
  };
}

/** Merge what quick-add recognised into a draft (its time wins only when it named one). */
function merged(base: Draft, text: string): Draft {
  const q = parseEvent(text, new Date());
  if (!q.matched) return { ...base, summary: q.summary, location: q.location || base.location, attendees: q.attendees.length ? q.attendees : base.attendees };
  return { ...base, summary: q.summary, allDay: q.allDay, start: q.start, end: q.end, location: q.location, attendees: q.attendees, rrule: q.rrule };
}

// ---------- ghost block ----------

let ghostDraft: Draft | null = null;

const minutesOf = (w: string): number => Number(w.slice(11, 13)) * 60 + Number(w.slice(14, 16));

export function paintGhost(): void {
  document.querySelectorAll('#calendar .cal-ev.ghost, #calendar .cal-cell.ghost-day').forEach((g) => {
    if (g.classList.contains('ghost-day')) g.classList.remove('ghost-day');
    else g.remove();
  });
  const d = ghostDraft;
  if (!d) return;
  const day = d.start.slice(0, 10);
  if (d.allDay) {
    document.querySelector(`#calendar .cal-cell[data-day="${day}"]`)?.classList.add('ghost-day');
    return;
  }
  const col = document.querySelector<HTMLElement>(`#calendar .cal-col[data-day="${day}"]`);
  if (!col) return;
  const s = minutesOf(d.start);
  const sameDay = d.end.slice(0, 10) === day;
  const e = sameDay ? minutesOf(d.end) : 1440;
  const g = document.createElement('div');
  g.className = 'cal-ev ghost';
  g.setAttribute('aria-hidden', 'true');
  for (const [k, v] of Object.entries({ '--s': s, '--d': Math.max(15, e - s), '--c': 0, '--n': 1, '--w': 1 })) g.style.setProperty(k, String(v));
  const t = document.createElement('span');
  t.className = 't';
  t.textContent = d.summary || '(no title)';
  const tm = document.createElement('span');
  tm.className = 'tm';
  tm.textContent = `${d.start.slice(11)} – ${d.end.slice(11)}`;
  g.append(t, tm);
  col.append(g);
}

export function setGhost(d: Draft | null): void {
  ghostDraft = d;
  paintGhost();
}

// ---------- popover ----------

let pop: HTMLElement | null = null;
let draft: Draft | null = null;

function zoomOf(): number { return parseFloat(getComputedStyle(document.documentElement).zoom) || 1; }

function place(anchor: Element | null): void {
  if (!pop) return;
  const z = zoomOf();
  const a = (anchor ?? document.getElementById('calendar') ?? document.body).getBoundingClientRect();
  const p = pop.getBoundingClientRect();
  let left = a.right + 8;
  if (left + p.width > innerWidth - 8) left = a.left - p.width - 8;
  if (left < 8) left = Math.min(Math.max(8, a.left), innerWidth - p.width - 8);
  let top = a.top;
  if (top + p.height > innerHeight - 8) top = innerHeight - p.height - 8;
  pop.style.left = `${Math.max(8, left) / z}px`;
  pop.style.top = `${Math.max(8, top) / z}px`;
}

function closePop(): void {
  if (pop?.matches(':popover-open')) pop.hidePopover();
}

function ensurePop(): HTMLElement {
  if (pop?.isConnected) return pop;
  pop = document.createElement('div');
  pop.className = 'cal-pop cal-create';
  pop.setAttribute('popover', 'auto');
  pop.setAttribute('role', 'dialog');
  pop.setAttribute('aria-label', 'New event');
  pop.innerHTML = `<form class="cc-form"><input class="cc-title" type="text" placeholder="Add title, e.g. Lunch 12:30 at Luna" aria-label="Title" autocomplete="off">
<p class="cc-when"></p><div class="cc-acts"><button type="button" class="cal-btn ghost" data-cc="more">More options <kbd>Tab</kbd></button>
<button type="submit" class="cal-btn primary" data-cc="save">Save <kbd>↵</kbd></button></div></form>`;
  document.body.append(pop);
  const input = pop.querySelector<HTMLInputElement>('.cc-title')!;
  const when = pop.querySelector<HTMLElement>('.cc-when')!;
  const base = (): Draft => draft!;
  const current = (): Draft => merged(base(), input.value);
  const paint = (): void => {
    const d = current();
    when.textContent = previewLine({ ...d, matched: true }).replace(/^.*? · /, '');
    setGhost(d);
  };
  input.addEventListener('input', paint);
  const more = (): void => { const d = current(); closePop(); void openEditor(null, d); };
  pop.querySelector('[data-cc=more]')!.addEventListener('click', more);
  pop.querySelector('form')!.addEventListener('submit', (e) => {
    e.preventDefault();
    const d = current();
    closePop();
    void saveNew(d);
  });
  input.addEventListener('keydown', (e) => {
    if ((e.key === 'Tab' && !e.shiftKey) || (e.key.toLowerCase() === 'e' && (e.ctrlKey || e.metaKey))) { e.preventDefault(); more(); }
    else if (e.key === 'Escape') { e.preventDefault(); closePop(); }
    e.stopPropagation();
  });
  pop.addEventListener('toggle', (e) => { if ((e as ToggleEvent).newState === 'closed') { setGhost(null); draft = null; } });
  (pop as HTMLElement & { _paint?: () => void })._paint = paint;
  return pop;
}

/** Open the quick create popover for a slot (minutes null = all-day). */
export function openCreate(d: Draft, anchor: Element | null): void {
  if (!writable()) return;
  const p = ensurePop();
  draft = d;
  const input = p.querySelector<HTMLInputElement>('.cc-title')!;
  input.value = d.summary;
  p.style.left = '-9999px';
  p.style.top = '0px';
  if (!p.matches(':popover-open')) p.showPopover();
  (p as HTMLElement & { _paint?: () => void })._paint?.();
  place(anchor ?? document.querySelector('#calendar .cal-ev.ghost') ?? document.querySelector('#calendar .cal-slotsel'));
  input.focus();
}

// ---------- quick-add field ----------

function quickField(): void {
  let hint: HTMLElement | null = null;
  const hintFor = (input: HTMLInputElement): HTMLElement => {
    if (hint?.isConnected) return hint;
    hint = document.createElement('p');
    hint.className = 'cal-quick-hint';
    hint.setAttribute('aria-live', 'polite');
    input.insertAdjacentElement('afterend', hint);
    return hint;
  };
  const isQuick = (t: EventTarget | null): t is HTMLInputElement => t instanceof HTMLInputElement && t.matches('[data-cal-quick]');
  document.addEventListener('input', (e) => {
    if (!isQuick(e.target)) return;
    const v = e.target.value.trim();
    const h = hintFor(e.target);
    if (!v) { h.textContent = ''; h.hidden = true; setGhost(null); return; }
    const q = parseEvent(v, new Date());
    h.hidden = false;
    h.textContent = `${previewLine(q)}  ·  ↵ save · Tab more`;
    setGhost({ ...q, tz: displayTz, description: '', meet: false });
  });
  document.addEventListener('keydown', (e) => {
    if (!isQuick(e.target)) return;
    const input = e.target;
    const v = input.value.trim();
    const done = (): void => { input.value = ''; if (hint) { hint.textContent = ''; hint.hidden = true; } setGhost(null); };
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); done(); input.blur(); return; }
    if (!v) return;
    const q = parseEvent(v, new Date());
    const d: Draft = { ...q, tz: displayTz, description: '', meet: false };
    if (e.key === 'Enter') {
      e.preventDefault();
      e.stopPropagation();
      done();
      input.blur();
      void saveNew(d);
    } else if (e.key === 'Tab' && !e.shiftKey) {
      e.preventDefault();
      e.stopPropagation();
      done();
      void openEditor(null, d);
    }
  }, true);
  document.addEventListener('focusout', (e) => {
    if (isQuick(e.target) && hint && !e.target.value.trim()) hint.hidden = true;
  });
}

export function initCreate(): void {
  document.addEventListener('cal-slot', (e) => {
    const { day, minutes } = (e as CustomEvent<{ day: string; minutes: number | null }>).detail ?? {};
    if (!day || !writable()) return;
    // A drag-create already opened the popover with its own range.
    if (dragOpened) return;
    const anchor = minutes === null
      ? document.querySelector(`#calendar .cal-cell[data-day="${day}"]`)
      : null;
    openCreate(slotDraft(day, minutes ?? null), anchor);
  });
  document.addEventListener('cal-changed', () => requestAnimationFrame(() => requestAnimationFrame(paintGhost)));
  quickField();
}

let dragOpened = false;
/** Called by drag-create: suppresses the click's `cal-slot` that follows the pointer up. */
export function openFromDrag(d: Draft, anchor: Element | null): void {
  dragOpened = true;
  // After the pointerup / click of the drag, else light dismiss closes the popover at once.
  setTimeout(() => { dragOpened = false; openCreate(d, anchor); }, 0);
}
