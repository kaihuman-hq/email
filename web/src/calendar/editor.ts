// Event editor (r2 D5): `<dialog>` sheet in the compose style. Title, all-day, start / end, zone, repeat, place,
// guests (recipient autocomplete), Meet, description; "what happens" line; Save Ctrl/⌘ ↵, Cancel Esc.
import { enhanceRecipients } from '../islands/recipients';
import { getEvent } from './api.ts';
import { displayTz, saveChange, saveNew } from './actions.ts';
import { draftFromEvent, exclusiveEnd, inclusiveEnd, patchFrom, validate, whatHappens, type Draft } from './edit-core.ts';
import { describe, presetId, presets } from './rrule-core.ts';
import type { CalEvent } from './types.ts';

const addMin = (wall: string, min: number): string => {
  const t = new Date(`${wall}:00Z`).getTime() + min * 60_000;
  return new Date(t).toISOString().slice(0, 16);
};

function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Record<string, unknown> = {}, ...kids: (Node | string)[]): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === 'class') e.className = String(v);
    else if (k.startsWith('data-') || k.startsWith('aria-') || k === 'for') e.setAttribute(k, String(v));
    else (e as unknown as Record<string, unknown>)[k] = v;
  }
  e.append(...kids);
  return e;
}

const field = (label: string, input: HTMLElement, cls = ''): HTMLElement =>
  h('label', { class: `ce-field ${cls}`.trim() }, h('span', { class: 'ce-label' }, label), input);

let zones: string[] | null = null;
const zoneList = (): string[] => {
  if (!zones) {
    const sv = (Intl as unknown as { supportedValuesOf?: (k: string) => string[] }).supportedValuesOf;
    zones = sv ? sv('timeZone') : [displayTz];
    if (!zones.includes(displayTz)) zones.unshift(displayTz);
  }
  return zones;
};

/** Open the editor for an existing event (fetches the series rule for instances) or a new draft. */
export async function openEditor(ev: CalEvent | null, draft?: Draft): Promise<void> {
  let base = ev;
  if (ev && ev.recurring_id && !ev.rrule.length) {
    try { base = { ...ev, rrule: (await getEvent(ev.id)).rrule ?? [] }; } catch { /* keep the instance; repeat shows "Does not repeat" */ }
  }
  const before = base ? draftFromEvent(base, displayTz) : null;
  show(base, draft ?? before ?? blank());
}

function blank(): Draft {
  const n = new Date();
  n.setMinutes(n.getMinutes() < 30 ? 30 : 60, 0, 0);
  const p = (x: number): string => String(x).padStart(2, '0');
  const start = `${n.getFullYear()}-${p(n.getMonth() + 1)}-${p(n.getDate())}T${p(n.getHours())}:${p(n.getMinutes())}`;
  return { summary: '', allDay: false, start, end: addMin(start, 60), tz: displayTz, location: '', description: '', attendees: [], rrule: [], meet: false };
}

function show(ev: CalEvent | null, d0: Draft): void {
  document.querySelector('dialog.cal-editor')?.remove();
  const before = ev ? draftFromEvent(ev, displayTz) : null;
  if (before && ev?.rrule.length) before.rrule = [...ev.rrule];
  const isNew = !ev;
  const d: Draft = { ...d0, tz: d0.tz || displayTz, attendees: [...d0.attendees], rrule: [...d0.rrule] };

  const title = h('input', { type: 'text', class: 'ce-title', placeholder: 'Add title', value: d.summary, 'aria-label': 'Title', autocomplete: 'off' });
  const allDay = h('input', { type: 'checkbox', checked: d.allDay });
  const sDate = h('input', { type: 'date', required: true, 'aria-label': 'Start date' });
  const sTime = h('input', { type: 'time', step: 900, 'aria-label': 'Start time' });
  const eDate = h('input', { type: 'date', required: true, 'aria-label': 'End date' });
  const eTime = h('input', { type: 'time', step: 900, 'aria-label': 'End time' });
  const tz = h('select', { 'aria-label': 'Time zone' });
  for (const z of zoneList()) tz.append(h('option', { value: z, selected: z === d.tz }, z.replace(/_/g, ' ')));
  const tzBox = h('details', { class: 'ce-tz', open: d.tz !== displayTz }, h('summary', {}, 'Time zone'), tz);
  const repeat = h('select', { 'aria-label': 'Repeat' });
  const place = h('input', { type: 'text', value: d.location, placeholder: 'Add place', autocomplete: 'off' });
  const guests = h('input', { type: 'text', value: d.attendees.join(', '), placeholder: 'Add guests', autocomplete: 'off', 'data-recipients': '', name: 'to' });
  const guestRow = h('div', { class: 'row ce-guests' }, guests);
  const meet = h('input', { type: 'checkbox', checked: d.meet || !!ev?.meet_link, disabled: !!ev?.meet_link });
  const desc = h('textarea', { rows: 4, placeholder: 'Add description', value: d.description });
  const line = h('p', { class: 'ce-what', 'aria-live': 'polite' });
  const save = h('button', { type: 'submit', class: 'cal-btn primary', 'data-ce': 'save' }, 'Save ', h('kbd', {}, 'Ctrl ↵'));
  const cancel = h('button', { type: 'button', class: 'cal-btn ghost', 'data-ce': 'cancel' }, 'Cancel ', h('kbd', {}, 'Esc'));

  const setWhen = (): void => {
    const [sd, st = ''] = d.start.split('T');
    const [ed, et = ''] = d.end.split('T');
    sDate.value = sd ?? '';
    eDate.value = d.allDay ? inclusiveEnd(ed ?? '') : (ed ?? '');
    sTime.value = st;
    eTime.value = et;
    for (const x of [sTime, eTime, tzBox]) x.hidden = d.allDay;
  };
  const fillRepeat = (): void => {
    const day = d.start.slice(0, 10);
    repeat.replaceChildren();
    const id = presetId(d.rrule, day);
    for (const p of presets(day)) repeat.append(h('option', { value: p.id, selected: p.id === id }, p.label));
    if (id === 'custom') repeat.append(h('option', { value: 'custom', selected: true }, describe(d.rrule)));
  };
  const read = (): void => {
    d.summary = title.value;
    d.allDay = allDay.checked;
    d.tz = tz.value || displayTz;
    d.location = place.value.trim();
    d.description = desc.value;
    d.attendees = guests.value.split(/[,;\s]+/).map((s) => s.replace(/^.*<|>$/g, '').trim()).filter(Boolean);
    d.meet = meet.checked && !ev?.meet_link;
    if (d.allDay) {
      d.start = sDate.value;
      d.end = eDate.value ? exclusiveEnd(eDate.value) : exclusiveEnd(sDate.value);
    } else {
      d.start = `${sDate.value}T${sTime.value || '09:00'}`;
      d.end = `${eDate.value || sDate.value}T${eTime.value || sTime.value || '10:00'}`;
    }
    const sel = repeat.value;
    if (sel !== 'custom') d.rrule = presets(d.start.slice(0, 10)).find((p) => p.id === sel)?.lines ?? [];
  };
  const paint = (): void => {
    const err = validate(d);
    line.classList.toggle('err', !!err);
    line.textContent = err ?? whatHappens(d, { isNew, before: ev ?? undefined, notify: true });
    save.disabled = !!err;
  };

  // Keep the duration when the start moves; all-day toggles between a day and 09:00-10:00.
  let dur = d.allDay ? 60 : Math.max(15, (Date.parse(`${d.end}:00Z`) - Date.parse(`${d.start}:00Z`)) / 60_000);
  const onStart = (): void => {
    const oldStart = d.start;
    read();
    if (!d.allDay && d.start !== oldStart) {
      d.end = addMin(d.start, dur);
      setWhen();
    } else if (d.allDay && d.end <= d.start) {
      d.end = exclusiveEnd(d.start);
      setWhen();
    }
    fillRepeat();
    paint();
  };
  sDate.addEventListener('change', onStart);
  sTime.addEventListener('change', onStart);
  for (const x of [eDate, eTime]) x.addEventListener('change', () => {
    read();
    if (!d.allDay) dur = Math.max(15, (Date.parse(`${d.end}:00Z`) - Date.parse(`${d.start}:00Z`)) / 60_000);
    paint();
  });
  allDay.addEventListener('change', () => {
    const day = sDate.value;
    d.allDay = allDay.checked;
    if (d.allDay) { d.start = day; d.end = exclusiveEnd(day); }
    else { d.start = `${day}T09:00`; d.end = addMin(d.start, dur); }
    setWhen();
    paint();
  });
  for (const x of [title, place, guests, desc, tz, repeat, meet]) {
    x.addEventListener('input', () => { read(); paint(); });
    x.addEventListener('change', () => { read(); paint(); });
  }

  const form = h('form', { class: 'sheet ce-sheet', method: 'dialog' },
    h('header', { class: 'ce-head' }, h('strong', {}, isNew ? 'New event' : 'Edit event')),
    h('div', { class: 'ce-body' },
      title,
      h('div', { class: 'ce-when' },
        field('Starts', h('div', { class: 'ce-dt' }, sDate, sTime)),
        field('Ends', h('div', { class: 'ce-dt' }, eDate, eTime)),
        h('label', { class: 'ce-check' }, allDay, ' All day'),
      ),
      tzBox,
      field('Repeat', repeat),
      field('Place', place),
      field('Guests', guestRow),
      guestStatus(ev),
      h('label', { class: 'ce-check' }, meet, ev?.meet_link ? ' Google Meet added' : ' Add Google Meet'),
      field('Description', desc),
    ),
    h('footer', { class: 'ce-foot' }, line, h('span', { class: 'ce-spacer' }), cancel, save),
  );
  const dlg = h('dialog', { class: 'cal-editor', 'aria-label': isNew ? 'New event' : 'Edit event' }, form);
  document.body.append(dlg);
  enhanceRecipients(form);
  setWhen();
  fillRepeat();
  paint();

  let busy = false;
  const submit = async (): Promise<void> => {
    if (busy) return;
    read();
    if (validate(d)) { paint(); return; }
    busy = true;
    save.disabled = true;
    let ok: boolean;
    if (isNew) ok = await saveNew(d);
    else {
      const patch = patchFrom(before!, d);
      if (d.meet) patch.meet = true;
      ok = await saveChange(ev!, patch, null);
    }
    busy = false;
    if (ok) { dlg.close(); dlg.remove(); } else paint();
  };
  form.addEventListener('submit', (e) => { e.preventDefault(); void submit(); });
  cancel.addEventListener('click', () => { dlg.close(); dlg.remove(); });
  dlg.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); void submit(); }
    e.stopPropagation();
  });
  dlg.addEventListener('close', () => dlg.remove());
  dlg.showModal();
  title.focus();
  title.select();
}

function guestStatus(ev: CalEvent | null): HTMLElement {
  const ul = h('ul', { class: 'cal-guests ce-status' });
  const mark: Record<string, string> = { accepted: '✓', declined: '✕', tentative: '?', needsAction: '·' };
  for (const a of ev?.attendees ?? []) {
    if (a.me) continue;
    ul.append(h('li', { class: `st-${a.status || 'needsAction'}` }, h('span', { class: 'mark', 'aria-hidden': 'true' }, mark[a.status] ?? '·'), h('span', { class: 'who' }, a.name || a.email)));
  }
  ul.hidden = !ul.childElementCount;
  return ul;
}
