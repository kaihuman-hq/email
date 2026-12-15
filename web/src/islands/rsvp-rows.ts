// Invite rows (v18): answer a calendar invite from the list (buttons on the row, Shift Y / T / N).
// Delegated on the document so lists, overview quads and zen all work.
import { toast } from '../toast';
import { cursor } from '../list';
import { ANSWERS, type Answer, answerLabel, confirmText, pressedState, otherSet, type OverlaySet } from '../rsvp-core';

const rowOf = (el: Element): HTMLElement | null => el.closest<HTMLElement>('.thread-row');
const chipOf = (row: HTMLElement): HTMLElement | null => row.querySelector<HTMLElement>('.chip-invite');
const titleOf = (row: HTMLElement): string => (row.querySelector('.subject')?.textContent ?? '').replace(/\s+/g, ' ').replace(/^Unread:\s*/, '').trim();

function setChip(row: HTMLElement, answer: Answer | null): void {
  const chip = chipOf(row);
  if (!chip) return;
  let st = chip.querySelector<HTMLElement>('.rsvp-state');
  if (!answer) {
    st?.remove();
    delete chip.dataset.rsvp;
    return;
  }
  chip.dataset.rsvp = answer;
  if (!st) {
    st = Object.assign(document.createElement('span'), { className: 'rsvp-state' });
    chip.append(' ', st);
  }
  st.textContent = answerLabel(answer);
}

function setPressed(box: HTMLElement, answer: Answer | null): void {
  const s = answer ? pressedState(answer) : null;
  const tg = box.closest('.row-actions')?.querySelector<HTMLElement>('[data-set-toggle=cal]');
  if (tg) answer ? tg.setAttribute('data-rsvp', answer) : tg.removeAttribute('data-rsvp');
  for (const b of box.querySelectorAll<HTMLElement>('button.rsvp[data-answer]')) b.setAttribute('aria-pressed', String(!!s?.[b.dataset.answer as Answer]));
}

const current = (box: HTMLElement): Answer | null => (ANSWERS.find((a) => box.querySelector(`button.rsvp[data-answer=${a}][aria-pressed=true]`)) ?? null);

interface Out { via: string; moved?: { from?: unknown; to?: unknown } | null }
async function post(thrid: string, answer: string): Promise<Out> {
  const r = await fetch(`/threads/${encodeURIComponent(thrid)}/rsvp`, { method: 'POST', headers: { 'HX-Request': 'true', Accept: 'application/json' }, body: new URLSearchParams({ answer }) });
  if (!r.ok) throw new Error(String(r.status));
  return (await r.json()) as Out;
}

const loadDone = () => import('./rsvp-done');

/** Answer the invite on `row`; optimistic, reverted with an error toast on failure. */
export async function answerRow(row: HTMLElement | null, answer: Answer): Promise<boolean> {
  const box = row?.querySelector<HTMLElement>('.set-cal');
  const thrid = row?.dataset.thrid;
  if (!row || !box || !thrid || !box.querySelector('button.rsvp[data-answer]')) return false;
  const before = current(box);
  const shown = chipOf(row)?.dataset.rsvp as Answer | undefined;
  setPressed(box, answer);
  setChip(row, answer);
  try {
    const out = await post(thrid, answer);
    const plain = () => toast(confirmText(answer, titleOf(row), out.via));
    // Moved to Done (server): toast with Undo, row leaves; the chunk keeps app.js in budget.
    if (out.moved) void loadDone().then((m) => m.answered(thrid, answer, out, plain), plain);
    else plain();
  } catch {
    setPressed(box, before);
    setChip(row, before ?? shown ?? null);
    toast('Could not answer the invite.');
  }
  return true;
}

async function removeRow(row: HTMLElement): Promise<void> {
  const thrid = row.dataset.thrid;
  if (!thrid) return;
  try {
    await post(thrid, 'remove');
    row.querySelector('.set-cal')?.remove();
    row.querySelector('.row-actions')?.setAttribute('data-set', 'mail');
    chipOf(row)?.setAttribute('data-removed', '');
    toast(`Removed from calendar${titleOf(row) ? ` · ${titleOf(row)}` : ''}`);
  } catch {
    toast('Could not remove the event.');
  }
}

/** Swap the overlay of `row` between the calendar and the mail buttons (DOM state only). */
export function toggleSet(row: HTMLElement | null, to?: OverlaySet): boolean {
  const ov = row?.querySelector<HTMLElement>('.row-actions[data-set]');
  if (!ov) return false;
  ov.dataset.set = to ?? otherSet(ov.dataset.set === 'cal' ? 'cal' : 'mail');
  return true;
}

/** Shift Y / T / N: answer the invite of the cursor row. False when it has none. */
export function answerCursor(answer: Answer): boolean {
  const row = cursor();
  if (!row?.querySelector('.set-cal button.rsvp[data-answer]')) return false;
  void answerRow(row, answer);
  return true;
}

let bound = false;
export function initRsvpRows(): void {
  if (bound) return;
  bound = true;
  // Reader invite card (`/invites/{id}/rsvp`, htmx): the server names the move in HX-Trigger.
  // The chunk loads after the swap (the card's out-of-band send toast comes in with it).
  document.addEventListener('rsvp-moved', (e) => void loadDone().then((m) => m.onMovedEvent((e as CustomEvent).detail)));
  // Capture: the button must not reach the row's click handler (it would open the thread).
  document.addEventListener('click', (e) => {
    const tg = (e.target as Element).closest<HTMLElement>('button[data-set-toggle]');
    if (tg) {
      e.preventDefault();
      e.stopPropagation();
      toggleSet(rowOf(tg), tg.dataset.setToggle as OverlaySet);
      return;
    }
    const b = (e.target as Element).closest<HTMLElement>('button.rsvp');
    if (!b) return;
    e.preventDefault();
    e.stopPropagation();
    const row = rowOf(b);
    if (!row) return;
    if (b.dataset.actRsvp === 'remove') void removeRow(row);
    else if (b.dataset.answer) void answerRow(row, b.dataset.answer as Answer);
  }, true);
}
