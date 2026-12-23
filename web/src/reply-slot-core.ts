// Reply under the thread (v22 WP-B): pure rules for where a reply form goes, what Esc closes and
// what happens after a send. DOM work lives in `islands/actions.ts` (`reply`) and `sent.ts`.

export type Mode = 'reply' | 'all' | 'forward';

/** Where `r` / `a` / `Shift F` load the form: forwards keep the full pane; a reply goes into the
 * open thread's slot, or opens the thread first when only its list row is current. */
export function replyPlace(mode: Mode, current: string, open: string | null): 'pane' | 'slot' | 'open-then-slot' {
  if (mode === 'forward') return 'pane';
  return open === current ? 'slot' : 'open-then-slot';
}

/** Where an undone send puts its form back: the slot while that thread is still open there. */
export const restorePlace = (formThread: string, open: string | null, slot: boolean): 'slot' | 'pane' =>
  formThread && slot && open === formThread ? 'slot' : 'pane';

/** Esc order: an inline form closes first (draft kept), then the reader. */
export const escStep = (inlineOpen: boolean, reading: boolean): 'form' | 'reader' | 'none' =>
  inlineOpen ? 'form' : reading ? 'reader' : 'none';

/** After a successful send: an inline reply with `after=stay` only drops the form; Done / Waiting
 * advance as in v21; a pane form goes back to what was there before. */
export function afterSend(inline: boolean, after: string, thread: string): 'drop' | 'advance' | 'back' {
  if (thread && (after === 'done' || after === 'waiting')) return 'advance';
  return inline ? 'drop' : 'back';
}

/** URL of the form: `inline=1` only for slot replies. */
export function composeUrl(thread: string, mode: Mode, inline: boolean): string {
  const m = mode === 'reply' ? '' : `&mode=${mode}`;
  return `/compose?thread=${encodeURIComponent(thread)}${m}${inline ? '&inline=1' : ''}`;
}

/** Scroll position of `.thread-body` after the form lands: its bottom (Send) in view, but never so
 * far that less than `keep` px of the mail above stays on screen. Offsets relative to the scroller. */
export function replyScroll(slotTop: number, slotHeight: number, view: number, keep: number): number {
  const end = slotTop + slotHeight - view;
  return Math.max(0, Math.min(end, slotTop - Math.min(keep, view / 3)));
}

/** Live reload of the open thread (SSE `resync` / update, fix WP-2): no form = reload; an inline
 * reply of that thread is carried into the new `#reply-slot`; a pane composer blocks it. */
export const reloadKeeps = (form: { inline: boolean; thread: string } | null, open: string): 'reload' | 'carry' | 'skip' =>
  !form ? 'reload' : form.inline && form.thread === open ? 'carry' : 'skip';

/** Quote card (compose WP-2): open in the full editor (the first lines are readable at once),
 * closed in an inline reply (room for the body). Mirrors the server's `open` attribute. */
export const quoteOpen = (inline: boolean): boolean => !inline;
