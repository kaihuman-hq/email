// RSVP -> Done (mobile2 WP-0 R1), a chunk (app.js budget): loaded by `rsvp-rows.ts` when an answer
// is sent from a row (Shift Y / T / N, chip, overlay) or the reader card fires `rsvp-moved`.
import { toast } from '../toast';
import { removeRows } from '../list';
import type { Answer } from '../rsvp-core';
import { movedFrom, movedText, triggerDetail, undoBody } from '../rsvp-done-core';
import { armAdvance, closeReader, refresh, send, settle } from './actions';

const listRow = (thrid: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`#list .thread-row[data-thrid="${CSS.escape(thrid)}"]`);

/** The answer moved the thread to Done (server, `workflow::rsvp_done`): the row leaves like `e`,
 * an open reader advances like Done, and the toast offers Undo = plain move back (answer stays). */
export function movedToDone(thrid: string, from: string, answer: Answer): void {
  if (document.querySelector<HTMLElement>('#pane article[data-thrid]')?.dataset.thrid === thrid) {
    armAdvance();
    closeReader();
  }
  const row = listRow(thrid);
  if (row) removeRows([row]);
  settle();
  const back = (): void => {
    void send(`/threads/${encodeURIComponent(thrid)}/container`, undoBody(from)).then(refresh, () => {});
  };
  // Reader card: the out-of-band send toast (undo of the RSVP mail) stays; its Undo / `z` also
  // moves the thread back, so one visible undo undoes the whole answer.
  const sending = document.querySelector<HTMLElement>('#toast-root [data-outbox-id]')?.dataset.outboxId;
  if (sending) {
    const on = (e: Event): void => {
      if ((e as CustomEvent<{ id?: string }>).detail?.id !== sending) return;
      window.removeEventListener('outbox-cancelled', on);
      back();
    };
    window.addEventListener('outbox-cancelled', on);
    setTimeout(() => window.removeEventListener('outbox-cancelled', on), 120_000);
    return;
  }
  toast(movedText(answer), () => {
    back();
    toast('Move undone');
  });
}

/** A row answer's JSON (`POST /threads/{id}/rsvp`); `plain` = the old toast when nothing moved. */
export function answered(thrid: string, answer: Answer, out: { moved?: { from?: unknown; to?: unknown } | null }, plain: () => void): void {
  const from = movedFrom(out);
  if (from) movedToDone(thrid, from, answer);
  else plain();
}

/** `rsvp-moved` from the reader card's HX-Trigger. Deferred: the card and its out-of-band send
 * toast are swapped in after the trigger fires. */
export function onMovedEvent(detail: unknown): void {
  const d = triggerDetail(detail);
  if (d) setTimeout(() => movedToDone(d.thrid, d.from, d.answer), 0);
}
