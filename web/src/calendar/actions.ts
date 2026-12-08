// Calendar writes (WP-C): save new / changed events, delete, RSVP, one-level undo (`z`, 10 s), the scope and
// notify questions, and the wiring of the editing package (`initCalendarEdit`). Optimistic through `store.apply`,
// rolled back with `store.revert`; `changed` (412) refetches the months.
import { toast, runUndo } from '../toast';
import { ApiError, createEvent, deleteEvent, failText, rsvp, updateEvent } from './api.ts';
import { askNotify, askScope } from './dialogs.ts';
import { inverse, scopeOptions, toInput, validate, zonedTs, type Draft, type EventInput, type Scope, type Undo } from './edit-core.ts';
import { store, type Op } from './store.ts';
import type { CalEvent, RsvpStatus } from './types.ts';
import { initCreate } from './create.ts';
import { initDrag } from './drag.ts';
import { openEditor } from './editor.ts';

export const displayTz = Intl.DateTimeFormat().resolvedOptions().timeZone;
const root = (): HTMLElement | null => document.getElementById('calendar');
export const writable = (): boolean => (store.meta.loaded ? store.meta.writable : root()?.dataset.writable === 'true');

/** Guests other than me (and the organizer, who is me for events I may edit). */
export const otherGuests = (ev: CalEvent | null): number =>
  ev ? ev.attendees.filter((a) => !a.me && a.email.toLowerCase() !== ev.organizer.toLowerCase()).length : 0;

// ---------- undo ----------

let last: { fn: () => void; at: number } | null = null;

function offerUndo(msg: string, u: Undo | null, scope: Scope, notify: boolean): void {
  if (!u) { last = null; toast(msg); return; }
  let used = false;
  const fn = (): void => {
    if (used) return;
    used = true;
    last = null;
    void runUndoOp(u, scope, notify);
  };
  last = { fn, at: performance.now() };
  toast(msg, fn);
}

function undoKey(): void {
  const l = last;
  if (l && performance.now() - l.at < 10_000) { if (!runUndo()) l.fn(); return; }
  toast('Nothing to undo');
}

async function runUndoOp(u: Undo, scope: Scope, notify: boolean): Promise<void> {
  try {
    if (u.kind === 'delete') {
      const ev = store.byId(u.id);
      store.apply({ kind: 'delete', id: u.id });
      await deleteEvent(u.id, ev?.etag ?? '', 'this', notify);
    } else if (u.kind === 'create') {
      const r = await createEvent(u.input, notify);
      store.apply({ kind: 'create', id: r.id, event: r });
    } else {
      const ev = store.byId(u.id);
      const s = scope === 'all' ? 'all' : 'this';
      const r = await updateEvent(u.id, u.patch, ev?.etag ?? '', s, notify);
      if (s === 'all') await store.refresh(true);
      else store.apply({ kind: 'update', id: r.id, event: r });
    }
    toast('Undone');
  } catch (e) {
    fail(e);
  }
}

function fail(e: unknown): void {
  toast(failText(e));
  if (e instanceof ApiError && e.code === 'changed') void store.refresh(true);
}

const closeViewPop = (): void => {
  const p = document.getElementById('cal-pop');
  if (p?.matches(':popover-open')) p.hidePopover();
};

// ---------- create ----------

let tmp = 0;
/** Placeholder event for the optimistic create (replaced by Google's resource). */
export function tempEvent(d: Draft): CalEvent {
  const id = `tmp${++tmp}`;
  const ts = (w: string): number => (d.allDay ? Date.parse(`${w}T00:00:00Z`) / 1000 : zonedTs(w, d.tz || displayTz));
  return {
    id, etag: '', recurring_id: null, ical_uid: id, all_day: d.allDay, start_ts: ts(d.start), end_ts: ts(d.end),
    start_date: d.allDay ? d.start : null, end_date: d.allDay ? d.end : null, tz: d.tz, status: 'confirmed',
    summary: d.summary.trim(), location: d.location, description: d.description, html_link: '', meet_link: '',
    organizer: '', is_organizer: true, my_status: '',
    attendees: d.attendees.map((email) => ({ email, name: '', status: 'needsAction', optional: false, me: false })),
    rrule: [...d.rrule], color: '',
  };
}

/** Save a new event; true when Google has it. */
export async function saveNew(d: Draft): Promise<boolean> {
  if (!writable()) { toast('Calendar is read only'); return false; }
  const err = validate(d);
  if (err) { toast(err); return false; }
  const notify = d.attendees.length ? await askNotify(d.attendees.length, 'invite') : false;
  if (notify === null) return false;
  const t = tempEvent(d);
  const op: Op = { kind: 'create', id: t.id, event: t };
  store.apply(op);
  try {
    const r = await createEvent(toInput(d), notify);
    store.revert(op);
    store.apply({ kind: 'create', id: r.id, event: r });
    if (d.rrule.length) void store.refresh(true);
    offerUndo('Saved', { kind: 'delete', id: r.id }, 'this', notify);
    return true;
  } catch (e) {
    store.revert(op);
    fail(e);
    return false;
  }
}

// ---------- update ----------

/**
 * Save a change of `ev`. `optimistic` = fields the store shows at once (drag); null when the caller waits.
 * Asks the scope for recurring events (default "This event") and whether to notify guests. False = not saved.
 */
export async function saveChange(ev: CalEvent, patch: EventInput, optimistic: Partial<CalEvent> | null): Promise<boolean> {
  if (!writable()) { toast('Calendar is read only'); return false; }
  if (!Object.keys(patch).length) return true;
  const scopes = scopeOptions(ev, patch);
  const scope: Scope | null = scopes.length ? await askScope('Change', scopes) : 'this';
  if (!scope) return false;
  const nGuests = Math.max(otherGuests(ev), patch.attendees?.length ?? 0);
  const notify = nGuests && ev.is_organizer ? await askNotify(nGuests, 'update') : false;
  if (notify === null) return false;
  const op: Op | null = optimistic ? { kind: 'update', id: ev.id, patch: optimistic } : null;
  if (op) store.apply(op);
  try {
    const r = await updateEvent(ev.id, patch, ev.etag, scope, notify);
    if (scope !== 'this' || patch.rrule !== undefined) await store.refresh(true);
    else store.apply({ kind: 'update', id: ev.id, event: r });
    offerUndo('Saved', inverse({ kind: 'update', before: ev, patch, scope }, displayTz), scope, notify);
    return true;
  } catch (e) {
    if (op) store.revert(op);
    fail(e);
    return false;
  }
}

// ---------- delete ----------

export async function remove(id: string): Promise<void> {
  const ev = store.byId(id);
  if (!ev) return;
  if (!writable()) { toast('Calendar is read only'); return; }
  const scopes = scopeOptions(ev);
  const scope: Scope | null = scopes.length ? await askScope('Delete', scopes) : 'this';
  if (!scope) return;
  const n = otherGuests(ev);
  const notify = n && ev.is_organizer ? await askNotify(n, 'cancel') : false;
  if (notify === null) return;
  closeViewPop();
  const op: Op = { kind: 'delete', id };
  store.apply(op);
  try {
    await deleteEvent(id, ev.etag, scope, notify);
    if (scope !== 'this') void store.refresh(true);
    offerUndo('Deleted', inverse({ kind: 'delete', event: ev, scope }, displayTz), 'this', notify);
  } catch (e) {
    store.revert(op);
    fail(e);
  }
}

// ---------- RSVP ----------

type Answer = 'accepted' | 'declined' | 'tentative';
const LABEL: Record<Answer, string> = { accepted: 'Yes', declined: 'No', tentative: 'Maybe' };

export async function answer(id: string, a: Answer): Promise<void> {
  const ev = store.byId(id);
  if (!ev) return;
  if (!ev.my_status || ev.is_organizer) { toast('Not an invitation'); return; }
  if (!writable()) { toast('Calendar is read only'); return; }
  const recurring = ev.recurring_id !== null || ev.rrule.length > 0;
  const scope = recurring ? ((await askScope('Answer', ['this', 'all'])) as 'this' | 'all' | null) : 'this';
  if (!scope) return;
  const prev = ev.my_status;
  const mark = (s: RsvpStatus): Partial<CalEvent> => ({ my_status: s, attendees: ev.attendees.map((x) => (x.me ? { ...x, status: s } : x)) });
  const op: Op = { kind: 'update', id, patch: mark(a) };
  store.apply(op);
  try {
    const r = await rsvp(id, a, scope);
    if (scope === 'all') void store.refresh(true);
    else store.apply({ kind: 'update', id, event: r });
    const back = prev === 'accepted' || prev === 'declined' || prev === 'tentative' ? prev : null;
    if (!back) { last = null; toast(`Going: ${LABEL[a]}`); return; }
    let used = false;
    const fn = (): void => {
      if (used) return;
      used = true;
      last = null;
      void rsvp(id, back, scope).then((x) => { if (scope === 'all') void store.refresh(true); else store.apply({ kind: 'update', id, event: x }); toast('Undone'); }, fail);
    };
    last = { fn, at: performance.now() };
    toast(`Going: ${LABEL[a]}`, fn);
  } catch (e) {
    store.revert(op);
    fail(e);
  }
}

// ---------- wiring ----------

function onKey(e: Event): void {
  const { action, id } = (e as CustomEvent<{ action: string; id: string | null }>).detail ?? {};
  if (action === 'undo') { undoKey(); return; }
  if (!id) { if (action === 'edit' || action === 'delete') toast('Select an event first'); return; }
  const ev = store.byId(id);
  if (action === 'edit' && ev) { closeViewPop(); void openEditor(ev); }
  else if (action === 'delete') void remove(id);
  else if (action === 'yes') void answer(id, 'accepted');
  else if (action === 'no') void answer(id, 'declined');
  else if (action === 'maybe') void answer(id, 'tentative');
}

let started = false;
export function initCalendarEdit(): void {
  if (started) return;
  started = true;
  document.addEventListener('cal-key', onKey);
  initCreate();
  initDrag();
}
