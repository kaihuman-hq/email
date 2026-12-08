// Pure helpers of the invite rows (v18): RSVP answers, key map, optimistic state, toast text.
// Tested in rsvp-core.test.ts.
export type Answer = 'accepted' | 'tentative' | 'declined';
export const ANSWERS: Answer[] = ['accepted', 'tentative', 'declined'];

const LABEL: Record<Answer, string> = { accepted: 'Going', tentative: 'Maybe', declined: 'Not going' };
const PAST: Record<Answer, string> = { accepted: 'Accepted', tentative: 'Maybe', declined: 'Declined' };

/** Chip text for an answer. */
export const answerLabel = (a: Answer): string => LABEL[a];

/** Optimistic state of the three buttons after choosing `a`. */
export const pressedState = (a: Answer): Record<Answer, boolean> => ({ accepted: a === 'accepted', tentative: a === 'tentative', declined: a === 'declined' });

/** Shift Y / T / N; `null` for anything else. */
export function keyAnswer(key: string, shift: boolean): Answer | null {
  if (!shift) return null;
  return ({ Y: 'accepted', T: 'tentative', N: 'declined' } as Record<string, Answer>)[key] ?? null;
}

/** Toast after a saved answer: "Accepted · Roadmap review (Google Calendar)". */
export function confirmText(a: Answer, title: string, via: string): string {
  const where = via === 'calendar' ? 'Google Calendar' : 'reply sent';
  return `${PAST[a]}${title ? ` · ${title}` : ''} (${where})`;
}
