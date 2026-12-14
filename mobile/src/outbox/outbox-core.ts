// Outbox screen helpers: section order, badge, recipient line.
import type { Failed, Outbox, Scheduled, Unfiled } from '../api/types-manage.ts';

export type OutboxSection =
  | { key: 'failed'; title: string; items: Failed[] }
  | { key: 'scheduled'; title: string; items: Scheduled[] }
  | { key: 'unfiled'; title: string; items: Unfiled[] };

/** Non-empty sections, failed first. */
export function sections(o: Outbox): OutboxSection[] {
  const all: OutboxSection[] = [
    { key: 'failed', title: 'Failed to send', items: o.failed },
    { key: 'scheduled', title: 'Scheduled', items: o.scheduled },
    { key: 'unfiled', title: 'Sent, not filed', items: o.unfiled },
  ];
  return all.filter((s) => s.items.length > 0);
}

/** Failed sends: the More badge. */
export const badge = (o: Outbox | undefined): number => o?.failed.length ?? 0;

const first = (a: string) => {
  const m = /^\s*(.*?)\s*<[^>]*>\s*$/.exec(a);
  const n = m?.[1]?.replace(/^"|"$/g, '');
  if (n) return n.split(/\s+/)[0];
  const local = a.split('@')[0];
  return local || a;
};

/** "Ana, Ben +2" (first names or address local parts). */
export function toLine(to: readonly string[]): string {
  if (!to.length) return 'No recipients';
  const shown = to.slice(0, 2).map(first).join(', ');
  return to.length > 2 ? `${shown} +${to.length - 2}` : shown;
}
