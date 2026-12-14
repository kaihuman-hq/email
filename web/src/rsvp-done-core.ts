// RSVP -> Done (mobile2 WP-0 R1): an answered invite moves its thread to Done; the toast offers
// Undo = a plain move back (no rule; the answer stays). Pure parts, tested in rsvp-done-core.test.ts.
import { ANSWERS, type Answer } from './rsvp-core.ts';

const PAST: Record<Answer, string> = { accepted: 'Accepted', tentative: 'Maybe', declined: 'Declined' };
const FROM = new Set(['screener', 'needs-answer', 'waiting', 'feed', 'paper-trail']);

/** Toast after a moving answer: "Accepted · moved to Done". */
export const movedText = (a: Answer): string => `${PAST[a]} · moved to Done`;

/** Form body of the undo: `POST /threads/{id}/container`, no implicit rule. */
export const undoBody = (from: string): Record<string, string> => ({ container: from, always: '0' });

const container = (v: unknown): string | null => (typeof v === 'string' && FROM.has(v) ? v : null);

/** Previous container from a `POST /threads/{id}/rsvp` answer; null when nothing moved. */
export function movedFrom(v: { moved?: { from?: unknown; to?: unknown } | null }): string | null {
  return v.moved?.to === 'done' ? container(v.moved.from) : null;
}

export interface MovedDetail { thrid: string; from: string; answer: Answer }

/** The reader card's `rsvp-moved` event detail (HX-Trigger), validated; null when unusable. */
export function triggerDetail(d: unknown): MovedDetail | null {
  if (!d || typeof d !== 'object') return null;
  const o = d as Record<string, unknown>;
  const from = container(o.from);
  const answer = ANSWERS.find((a) => a === o.answer);
  if (typeof o.thrid !== 'string' || !o.thrid || !from || !answer) return null;
  return { thrid: o.thrid, from, answer };
}
