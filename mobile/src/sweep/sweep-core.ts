// Sweep (zero plan F1), pure: deck order, undo, estimate and the words on cards and pills.
import type { Container } from '../api/types.ts';
import type { OpZero, Sweep, SweepBatch, SweepChoice } from '../api/types-zero.ts';

const WEEK = 7 * 86400;
const CONTAINER: Record<string, string> = {
  feed: 'Feed', 'paper-trail': 'Records', 'needs-answer': 'Needs answer', waiting: 'Waiting', done: 'Done', screener: 'Screener',
};
export const containerName = (c?: Container | string) => (c ? CONTAINER[c] ?? c : 'Feed');
const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** "under a minute" / "about 2 min". */
export function estimate(sec: number): string {
  if (sec < 60) return 'under a minute';
  return `about ${Math.round(sec / 60)} min`;
}

/** Sweep header: "6 batches · 41 mails · about 2 min". */
export function headline(s: Sweep): string {
  return `${plural(s.batches.length, 'batch', 'batches')} · ${plural(s.total, 'mail')} · ${estimate(s.est_seconds)}`;
}

/** Today card line: "6 batches · ~2 min". */
export function todayLine(batches: number, sec: number): string {
  return `${plural(batches, 'batch', 'batches')} · ${sec < 60 ? '<1 min' : `~${Math.round(sec / 60)} min`}`;
}

export function actionLabel(c: SweepChoice): string {
  switch (c.action) {
    case 'done': return 'Done';
    case 'delete': return 'Delete';
    case 'delete_after': return `Delete after ${plural(c.days ?? 7, 'day')}`;
    case 'move': return `Move to ${containerName(c.to)}`;
    case 'unsub_delete': return 'Unsubscribe + delete';
    case 'snooze': return 'Snooze 1 week';
    case 'keep': return 'Keep';
  }
}

/** Stable key of a choice (React keys, test ids). */
export const choiceKey = (c: SweepChoice) => [c.action, c.days ?? c.to ?? ''].filter(Boolean).join(':');

/** The `sweep` op for a batch; `keep` never saves a rule; snooze without `until` = one week. */
export function opFor(b: SweepBatch, c: SweepChoice, rule: boolean, now: number): OpZero {
  const op: OpZero = { op: 'sweep', batch: b.id, ids: b.ids.slice(), action: c.action };
  if (c.days !== undefined) op.days = c.days;
  if (c.to !== undefined) op.to = c.to;
  if (c.action === 'snooze') op.until = c.until ?? now + WEEK;
  // the rule belongs to the suggested action: an alternative never saves it
  if (rule && b.rule && choiceKey(c) === choiceKey(b.suggest)) op.rule = true;
  return op;
}

/** Pill after a batch: "Stripe · 2 to Feed". */
export function pillText(b: SweepBatch, c: SweepChoice): string {
  const n = b.ids.length;
  const what = (() => {
    switch (c.action) {
      case 'done': return `${n} done`;
      case 'delete': case 'unsub_delete': return 'deleted';
      case 'delete_after': return `delete in ${plural(c.days ?? 7, 'day')}`;
      case 'move': return `${n} to ${containerName(c.to)}`;
      case 'snooze': return 'snoozed';
      case 'keep': return 'skipped';
    }
  })();
  return `${b.title} · ${what}`;
}

// ── Deck state: batches in server order; taken ones leave, an undo puts one back on top.
export interface DeckState { batches: SweepBatch[]; taken: string[]; handled: number }

/** New deck from the server's batches; `prev` keeps batches taken before a refetch out. */
export function start(batches: SweepBatch[], prev?: DeckState): DeckState {
  const taken = prev ? prev.taken.slice() : [];
  // taken batches the server no longer lists stay known, so an undo can put them back
  const kept = prev ? prev.batches.filter((b) => taken.includes(b.id) && !batches.some((x) => x.id === b.id)) : [];
  return { batches: [...batches, ...kept], taken, handled: prev ? prev.handled : 0 };
}

export function deck(s: DeckState): SweepBatch[] {
  const out = s.batches.filter((b) => !s.taken.includes(b.id));
  return out;
}

export function take(s: DeckState, id: string): DeckState {
  if (s.taken.includes(id)) return s;
  return { ...s, taken: [...s.taken, id], handled: s.handled + 1 };
}

/** An undo put rows back: the taken batch holding them returns to the top. */
export function restored(s: DeckState, ids: string[]): DeckState {
  const hit = [...s.taken].reverse().find((t) => s.batches.find((b) => b.id === t)?.ids.some((i) => ids.includes(i)));
  if (!hit) return s;
  const b = s.batches.find((x) => x.id === hit)!;
  return {
    batches: [b, ...s.batches.filter((x) => x.id !== hit)],
    taken: s.taken.filter((t) => t !== hit),
    handled: Math.max(0, s.handled - 1),
  };
}

/** Back (no server call): the last taken batch returns to the top. */
export function back(s: DeckState): DeckState {
  const last = s.taken[s.taken.length - 1];
  if (!last) return s;
  const b = s.batches.find((x) => x.id === last)!;
  return { batches: [b, ...s.batches.filter((x) => x.id !== last)], taken: s.taken.slice(0, -1), handled: Math.max(0, s.handled - 1) };
}

const SOURCE: Record<string, string> = {
  expired: 'Expired', superseded: 'Replaced by newer', proposed: 'Proposed to delete', notice: 'Notices',
  feed: 'Feed', todo: 'Old to-dos', rest: 'Older than 3 days',
};
/** The small chip on a batch card. */
export const sourceLabel = (s: string) => SOURCE[s] ?? s;

/** "5 mails · 4 unread". */
export function countLine(b: SweepBatch): string {
  return b.unread > 0 ? `${plural(b.count, 'mail')} · ${b.unread} unread` : plural(b.count, 'mail');
}

/** Swipe right hint: the suggested action; left = skip (keep for today). */
export const rightHint = (b: SweepBatch) => `${actionLabel(b.suggest)}  →`;

/** The one-time setup card's notice rules (zero plan F3), all on by default. */
export const NOTICE_KINDS: readonly { kind: string; label: string; does: string }[] = [
  { kind: 'code', label: 'Login codes', does: 'Done, delete after 1 day' },
  { kind: 'shipping', label: 'Shipping updates', does: 'Records, keep only the newest, delete after 30 days' },
  { kind: 'order', label: 'Order mail', does: 'Records, keep only the newest, delete after 30 days' },
  { kind: 'ci', label: 'CI results', does: 'Keep only the newest; a failure stays until it passes' },
  { kind: 'security', label: 'Security alerts', does: 'Records' },
  { kind: 'receipt', label: 'Receipts', does: 'Records' },
  { kind: 'account', label: 'Subscriptions and plans', does: 'Records' },
  { kind: 'review', label: 'Rating requests', does: 'Done, delete after 7 days' },
];
export const FEED_EXPIRE_DAYS = 7;
export const RECORDS_EXPIRE_DAYS = 30;

export interface SetupPick { kinds: string[]; feed: boolean }
export function setupIn(p: SetupPick, offer: { notice_rules: boolean; feed_expire: boolean }) {
  return {
    notice_rules: offer.notice_rules ? NOTICE_KINDS.map((k) => k.kind).filter((k) => p.kinds.includes(k)) : [],
    ...(offer.feed_expire && p.feed ? { feed_expire_days: FEED_EXPIRE_DAYS, records_expire_days: RECORDS_EXPIRE_DAYS } : {}),
  };
}
