// Invite card (pure): when-line, mode, answer words, the RSVP pill text and its Undo (a move back;
// the answer itself is not undone: it went out by mail / calendar).
import type { Container, Invite, Op, RsvpAnswer } from '../api/types.ts';

const WD = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const MON = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const p2 = (n: number) => String(n).padStart(2, '0');

/** Wall clock at `t` for a `getTimezoneOffset()` value. */
function local(t: number, tzo: number) {
  const d = new Date((t - tzo * 60) * 1000);
  return { day: `${WD[d.getUTCDay()]} ${d.getUTCDate()} ${MON[d.getUTCMonth()]}`, hm: `${p2(d.getUTCHours())}:${p2(d.getUTCMinutes())}` };
}

export function inviteWhen(inv: Pick<Invite, 'start' | 'end' | 'all_day'>, tzo: number): string {
  const a = local(inv.start, tzo);
  if (inv.all_day) return `${a.day}, all day`;
  const b = local(inv.end, tzo);
  return a.day === b.day ? `${a.day}, ${a.hm}–${b.hm}` : `${a.day}, ${a.hm} – ${b.day}, ${b.hm}`;
}

export type InviteMode = 'answer' | 'cancelled' | 'readonly';
export const inviteMode = (inv: Invite): InviteMode => (inv.cancelled ? 'cancelled' : inv.can_answer ? 'answer' : 'readonly');

export const ANSWERS: { answer: RsvpAnswer; label: string }[] = [
  { answer: 'yes', label: 'Accept' }, { answer: 'maybe', label: 'Maybe' }, { answer: 'no', label: 'Decline' },
];
const WORD: Record<RsvpAnswer, string> = { yes: 'Accepted', maybe: 'Maybe', no: 'Declined' };
export const answerWord = (a: RsvpAnswer): string => WORD[a];

type Moved = { from: Container; to: Container } | null;
export function rsvpPill(a: RsvpAnswer, moved: Moved): string {
  return moved ? `${WORD[a]} · moved to Done` : WORD[a];
}

/** Undo of the move only (no implicit rule: `always: false`); undefined when nothing moved. */
export function rsvpUndo(id: string, moved: Moved): Op[] | undefined {
  return moved ? [{ op: 'move', ids: [id], to: moved.from, always: false }] : undefined;
}
