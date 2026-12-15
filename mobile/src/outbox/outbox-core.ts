// Outbox screen helpers: section order, badge, recipient line.
import type { Failed, Outbox, Scheduled, SyncProblem, Unfiled } from '../api/types-manage.ts';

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

/** Compose route of a stored draft key: `new`, `new:<id>`, `<thread>`, `<thread>:fwd`, `resend:<id>`. */
export function draftRoute(key: string): string {
  if (key === 'new') return '/compose';
  if (key.startsWith('new:')) return `/compose?draft=${encodeURIComponent(key)}`;
  if (key.startsWith('resend:')) return resendRoute(key.slice(7));
  if (key.endsWith(':fwd')) return `/compose?thread=${encodeURIComponent(key.slice(0, -4))}&mode=forward`;
  return `/compose?thread=${encodeURIComponent(key)}`;
}

/** "Edit and resend": compose loads the failed row's prefill and sends with `resend_of`. */
export const resendRoute = (id: string): string => `/compose?resend=${encodeURIComponent(id)}`;

const FLAG: Record<string, [string, string]> = { '\\Seen': ['Mark read', 'Mark unread'], '\\Flagged': ['Star', 'Remove star'] };

/** One parked Gmail change in words: "Invoice · add Receipts, remove Work". */
export function problemLine(p: SyncProblem): string {
  const parts: string[] = [];
  if (p.kind === 'flags') {
    for (const f of p.add) parts.push(FLAG[f]?.[0] ?? `Set ${f}`);
    for (const f of p.remove) parts.push(FLAG[f]?.[1] ?? `Clear ${f}`);
  } else {
    if (p.add.length) parts.push(`add ${p.add.join(', ')}`);
    if (p.remove.length) parts.push(`remove ${p.remove.join(', ')}`);
  }
  const what = parts.join(', ') || 'Gmail change';
  return p.subject
    ? `${p.subject} · ${what.charAt(0).toLowerCase()}${what.slice(1)}`
    : `${what.charAt(0).toUpperCase()}${what.slice(1)}`;
}
