// Pure helpers of the rule suggestion line (zero plan F2), tested in suggest-core.test.ts.

export interface SuggestAct { id: string; days?: number; to?: string }
export interface Suggest { key: string; text: string; actions: SuggestAct[] }

/** Daily cap of suggestion lines (plan: at most 3 per day). */
export const PER_DAY = 3;

export const canShow = (s: Suggest, shown: number): boolean => !!s.key && s.actions.length > 0 && shown < PER_DAY;

const CONT: Record<string, string> = { records: 'Records', 'paper-trail': 'Records', feed: 'Feed', done: 'Done' };

export function actLabel(a: SuggestAct): string {
  switch (a.id) {
    case 'delete': return 'Always delete';
    case 'delete_after': return `${a.days ?? 7} days`;
    case 'archive': return 'Skip the inbox';
    case 'move': return `To ${CONT[a.to ?? ''] ?? a.to}`;
    default: return a.id;
  }
}

export function acceptBody(key: string, a: SuggestAct, apply: boolean): Record<string, string> {
  const out: Record<string, string> = { key, action: a.id };
  if (a.days != null) out.days = String(a.days);
  if (a.to) out.to = a.to;
  out.apply = apply ? '1' : '0';
  return out;
}
