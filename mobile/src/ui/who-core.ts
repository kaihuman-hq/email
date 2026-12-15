// Who a list row names: the sender, or on Sent rows (`to` present) "To: Bob Day, Cleo +2" with the
// first recipient on the avatar.
import type { Who } from '../api/types';

export interface RowWho {
  label: string;
  /** Whose tile / address the avatar shows. */
  who: Who;
  /** Name for the avatar's initials ('' for my own address). */
  avatarName: string;
}

const nameOf = (w: Who): string => (w.mine ? 'You' : w.name || w.addr);

export function rowWho(t: { from: Who; to?: Who[] }): RowWho {
  const to = t.to ?? [];
  if (!to.length) return { label: nameOf(t.from), who: t.from, avatarName: t.from.mine ? '' : t.from.name };
  const first = to[0];
  const names = to.slice(0, 2).map(nameOf).join(', ');
  const rest = to.length - 2;
  return { label: `To: ${names}${rest > 0 ? ` +${rest}` : ''}`, who: first, avatarName: first.mine ? '' : first.name };
}
