// Thread state actions: snooze (h), follow-up reminder (H), mute (M), set aside (s).
// They act on the open thread, the picked rows or the cursor row, like the label actions.
import htmx from 'htmx.org';
import { clearPicks, removeRows, targets, type Target } from '../list';
import { toast } from '../toast';
import { formatWhen, parseWhen, presets, remindPresets, unix } from '../when';
import { closeReader, moveTo, refresh, send, settle } from './actions';

export interface PaletteCmd { group: string; label: string; key?: string; desc?: string; disabled?: boolean; run: () => void; runAlways?: () => void }

const app = () => document.getElementById('app');
const openArticle = () => document.querySelector<HTMLElement>('#pane:not([data-closing]) article[data-thrid]');
const reading = () => !!app()?.classList.contains('has-pane');
const open = (mode: string): void => void window.dispatchEvent(new CustomEvent('open-palette', { detail: { mode } }));
const url = (id: string, what: string) => `/threads/${encodeURIComponent(id)}/${what}`;
const many = (n: number) => (n === 1 ? 'Conversation' : `${n} conversations`);

/** What an action applies to: the open thread, else picked rows or the cursor row. */
function subjects(): { items: Target[]; rows: HTMLElement[]; open: boolean } {
  const art = openArticle();
  if (art?.dataset.thrid) {
    const row = document.querySelector<HTMLElement>(`#list .thread-row[data-thrid="${CSS.escape(art.dataset.thrid)}"]`);
    return { items: [{ id: art.dataset.thrid, from: art.dataset.container ?? '' }], rows: row ? [row] : [], open: true };
  }
  if (reading()) return { items: [], rows: [], open: false };
  return { ...targets(), open: false };
}
export const stateCount = (): number => subjects().items.length;

/** The open thread's chips follow the change. */
function reloadChips(): void {
  const id = openArticle()?.dataset.thrid;
  if (id) void htmx.ajax('get', url(id, 'state'), { target: '.state-slot', swap: 'innerHTML' });
}
const settled = () => { refresh(); reloadChips(); };
/** The change went through: the rows are already gone (or unchanged), so the sidebar now and the
 * list once actions pause (v20 `settle`), not an immediate list refetch. Undo keeps `settled`. */
const done = () => { settle(); reloadChips(); };
const all = (items: Target[], what: string, values: Record<string, string>) => Promise.all(items.map((t) => send(url(t.id, what), values)));

// ── Snooze ───────────────────────────────────────────────────────────────────
/** Snooze the subjects until `d`; the rows leave the list; undo wakes them again. */
export function snoozeUntil(d: Date): void {
  const { items, rows } = subjects();
  if (!items.length) return;
  closeReader();
  removeRows(rows);
  clearPicks();
  void all(items, 'snooze', { until: String(unix(d)) }).then(done, settled);
  toast(`${many(items.length)} snoozed until ${formatWhen(d)}`, () => {
    void all(items, 'unsnooze', {}).then(done, settled);
    toast('Snooze undone');
  });
}

// ── Pickers (palette modes) ──────────────────────────────────────────────────
export const whenHint = (mode: string): string => (mode === 'snooze' ? 'Snooze until… e.g. 3h, fri 9' : 'Remind if no reply… e.g. 3d, fri');

/** Items of the `snooze` / `remind` pickers: typed time first (when it parses), then presets. */
export function whenItems(mode: string, q: string): PaletteCmd[] {
  const now = new Date();
  const group = mode === 'snooze' ? 'Snooze until' : 'Remind me';
  const pick = (d: Date) => (mode === 'snooze' ? snoozeUntil(d) : remindAt(d));
  const list: PaletteCmd[] = [];
  const typed = parseWhen(q, now);
  if (typed) list.push({ group: 'Custom', label: `${mode === 'snooze' ? 'Snooze until' : 'Remind me'} ${formatWhen(typed, now)}`, run: () => pick(typed) });
  for (const p of mode === 'snooze' ? presets(now) : remindPresets(now)) {
    if (!typed && q.trim() && !p.label.toLowerCase().includes(q.trim().toLowerCase())) continue;
    list.push({ group, label: p.label, key: formatWhen(p.at, now), run: () => pick(p.at) });
  }
  return list;
}

// ── Follow-up reminder ───────────────────────────────────────────────────────
/** Remind about the subjects at `d` unless someone replied by then. The rows stay. */
export function remindAt(d: Date): void {
  const { items } = subjects();
  if (!items.length) return;
  clearPicks();
  void all(items, 'remind', { at: String(unix(d)) }).then(done, settled);
  toast(`Reminder ${formatWhen(d)} if no reply`, () => {
    void all(items, 'remind', { at: '0' }).then(done, settled);
    toast('Reminder removed');
  });
}

// ── Mute / set aside (toggles) ───────────────────────────────────────────────
/** Current state of one thread, to decide which way a toggle goes. */
async function stateOf(id: string): Promise<Record<string, unknown>> {
  try {
    const r = await fetch(url(id, 'state'), { headers: { Accept: 'application/json' } });
    return r.ok ? ((await r.json()) as Record<string, unknown>) : {};
  } catch { return {}; }
}

/** Mute / unmute the subjects (muting archives them, so the rows leave the list). */
export async function toggleMute(): Promise<void> {
  const { items, rows } = subjects();
  const first = items[0];
  if (!first) return;
  const on = !(await stateOf(first.id)).muted;
  const value = (v: boolean) => ({ value: String(v) });
  if (on) {
    closeReader();
    removeRows(rows);
  }
  clearPicks();
  void all(items, 'mute', value(on)).then(done, settled);
  toast(`${many(items.length)} ${on ? 'muted' : 'unmuted'}`, () => {
    // Muting archived the threads: undo also moves them back to where they came from.
    const back = on ? items.filter((t) => t.from && t.from !== 'done') : [];
    void all(items, 'mute', value(!on))
      .then(() => Promise.all(back.map((t) => send(url(t.id, 'container'), { container: t.from }))))
      .then(done, settled);
    toast(on ? 'Mute undone' : 'Unmute undone');
  });
}

/** Set aside / put back the subjects (they stay in the list). */
export async function togglePin(): Promise<void> {
  const { items } = subjects();
  const first = items[0];
  if (!first) return;
  const on = !(await stateOf(first.id)).pinned;
  const value = (v: boolean) => ({ value: String(v) });
  clearPicks();
  void all(items, 'pin', value(on)).then(done, settled);
  toast(`${many(items.length)} ${on ? 'set aside' : 'put back'}`, () => {
    void all(items, 'pin', value(!on)).then(done, settled);
    toast(on ? 'Set aside undone' : 'Put back undone');
  });
}

/** Add the subjects to To do, or (in the To do view / open To do thread) put them back. */
export async function toggleTodo(): Promise<void> {
  const { items, rows } = subjects();
  const first = items[0];
  if (!first) return;
  const st = await stateOf(first.id);
  const on = !(first.from === 'todo' || st.todo === true);
  if (on) { moveTo('todo'); return; }
  // Remember where each to-do goes back to, so undo can restore it (the server clears it on complete).
  const prevs = new Map<string, string>();
  await Promise.all(items.map(async (t) => {
    const p = (t.id === first.id ? st : await stateOf(t.id)).todo_prev;
    if (typeof p === 'string' && p) prevs.set(t.id, p);
  }));
  closeReader();
  removeRows(rows);
  clearPicks();
  const value = (v: boolean) => ({ value: String(v) });
  void all(items, 'todo', value(false)).then(done, settled);
  toast(`${many(items.length)} put back`, () => {
    void Promise.all(items.map((t) => send(url(t.id, 'todo'), { ...value(true), ...(prevs.has(t.id) ? { prev: prevs.get(t.id)! } : {}) })))
      .then(done, settled);
    toast('Put back undone');
  });
}

/** Thread-level palette commands (spread into the palette's conversation group). */
export const stateThreadCommands: PaletteCmd[] = [
  { group: 'Conversation', label: 'Snooze…', key: 'h', run: () => open('snooze') },
  { group: 'Conversation', label: 'Set aside or put back', key: 's', run: () => void togglePin() },
  { group: 'Conversation', label: 'To do: add or put back', key: 't', run: () => void toggleTodo() },
  { group: 'Conversation', label: 'Mute or unmute', key: 'M', run: () => void toggleMute() },
  { group: 'Conversation', label: 'Remind me if no reply…', key: 'H', run: () => open('remind') },
];
/** "Go to" views (spread into the palette's navigation group). */
export const stateViews: PaletteCmd[] = [
  { group: 'Go to', label: 'Set aside', run: () => { closeReader(); void htmx.ajax('get', '/view/set-aside', '#list'); } },
  { group: 'Go to', label: 'To do', key: 'g t', run: () => { closeReader(); void htmx.ajax('get', '/view/todos', '#list'); } },
  { group: 'Go to', label: 'Snoozed', run: () => { closeReader(); void htmx.ajax('get', '/view/snoozed', '#list'); } },
];
export const snoozePicker = (): void => open('snooze');
export const remindPicker = (): void => open('remind');
