// iOS widget snapshot (pure). Same shape as the server's `GET /api/v1/widget` and the Swift
// `Snapshot` in targets/widget/Snapshot.swift: a change here needs the same change in both.
// Plan: docs/plans/mobile4-widgets.md. Times are unix seconds.
import type { Home, Item, Thread } from '../api/types';

export interface WidgetEvent { start: number; end: number; all_day: boolean; title: string; where?: string }
export interface WidgetTop { id: string; from: string; subject: string; at: number; unread: boolean }
export interface Snapshot {
  v: 1; at: number; open: number; needs_you: number;
  needs_answer: { total: number; unread: number };
  screener: { senders: number };
  waiting: { total: number };
  todos: { total: number };
  zero: { streak: number; best: number; done_today: boolean };
  agenda: WidgetEvent[];
  top: WidgetTop[];
}

export const MAX = 3;
/** App Group shared with the widget extension (app.json + targets/widget/expo-target.config.js). */
export const APP_GROUP = 'group.com.kaihuman.mail';
/** Keychain group for the Bearer token (without the team prefix iOS adds). */
export const KEYCHAIN_GROUP = 'com.kaihuman.mail.shared';
export const KEYS = { snapshot: 'kmail.widget.snapshot', base: 'kmail.widget.base', token: 'kmail.widget.token' } as const;

const thread = (i: Item): Thread => (i.t === 'stack' ? i.newest : i);

/** Snapshot from the app's Home answer. Agenda: what has not ended yet; top: the "Needs you" rows. */
export function fromHome(h: Home, now: number): Snapshot {
  const c = (k: string) => h.counts[k] ?? { total: 0, unread: 0 };
  const needs = h.sections.find((s) => s.key === 'needs-you')?.items ?? [];
  return {
    v: 1, at: now, open: h.open, needs_you: h.needs_you,
    needs_answer: { total: c('needs-answer').total, unread: c('needs-answer').unread },
    screener: { senders: h.screener.senders },
    waiting: { total: c('waiting').total },
    todos: { total: c('todos').total },
    zero: { ...h.zero },
    agenda: h.agenda.filter((e) => e.end > now).slice(0, MAX).map((e) => ({ ...e })),
    top: needs.slice(0, MAX).map(thread).map((t) => ({
      id: t.id, from: t.from.name.trim() || t.from.addr, subject: t.subject, at: t.at, unread: t.unread,
    })),
  };
}

const isNum = (x: unknown) => typeof x === 'number' && Number.isFinite(x);
const isObj = (x: unknown): x is Record<string, unknown> => !!x && typeof x === 'object' && !Array.isArray(x);

/** Shape errors of a snapshot (empty = valid). Used on the server answer and in tests. */
export function checkSnapshot(x: unknown): string[] {
  const e: string[] = [];
  if (!isObj(x)) return ['not an object'];
  if (x.v !== 1) e.push('v');
  for (const k of ['at', 'open', 'needs_you'] as const) if (!isNum(x[k])) e.push(k);
  const sub = (k: string, f: string[]) => {
    const o = x[k];
    if (!isObj(o)) { e.push(k); return; }
    for (const n of f) if (!isNum(o[n])) e.push(`${k}.${n}`);
  };
  sub('needs_answer', ['total', 'unread']); sub('screener', ['senders']);
  sub('waiting', ['total']); sub('todos', ['total']); sub('zero', ['streak', 'best']);
  if (isObj(x.zero) && typeof x.zero.done_today !== 'boolean') e.push('zero.done_today');
  if (!Array.isArray(x.agenda) || x.agenda.length > MAX) e.push('agenda');
  else x.agenda.forEach((a, i) => {
    if (!isObj(a) || !isNum(a.start) || !isNum(a.end) || typeof a.all_day !== 'boolean' || typeof a.title !== 'string') e.push(`agenda[${i}]`);
  });
  if (!Array.isArray(x.top) || x.top.length > MAX) e.push('top');
  else x.top.forEach((t, i) => {
    if (!isObj(t) || typeof t.id !== 'string' || typeof t.from !== 'string' || typeof t.subject !== 'string' || !isNum(t.at) || typeof t.unread !== 'boolean') e.push(`top[${i}]`);
  });
  return e;
}

/** Deep links the widgets open (expo-router paths under the `kmail` scheme). */
export const link = {
  needsAnswer: 'kmail://list?view=needs-answer',
  screener: 'kmail://screener',
  today: 'kmail://today',
  zero: 'kmail://zero',
  calendar: 'kmail://calendar',
  compose: 'kmail://compose',
  thread: (id: string) => `kmail://thread/${encodeURIComponent(id)}`,
} as const;

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** Lock Screen inline line, e.g. "3 need answer · 2 in Screener" or "Inbox zero". */
export function inlineText(s: Snapshot): string {
  const parts: string[] = [];
  if (s.needs_answer.total) parts.push(`${s.needs_answer.total} need answer`);
  if (s.screener.senders) parts.push(`${s.screener.senders} in Screener`);
  return parts.length ? parts.join(' · ') : 'Inbox zero';
}

/** Second line of the Inbox widget: "2 new" / "all read". */
export function unreadText(s: Snapshot): string {
  return s.needs_answer.unread ? `${s.needs_answer.unread} new` : 'all read';
}

export function screenerText(s: Snapshot): string {
  return s.screener.senders ? plural(s.screener.senders, 'sender to screen', 'senders to screen') : 'Screener clear';
}

/** Zero widget: "Day 5" / "Start a streak". */
export function streakText(s: Snapshot): string {
  return s.zero.streak > 0 ? `${plural(s.zero.streak, 'day', 'days')}` : 'No streak yet';
}

/** Ring fill for the Zero widget: 1 at inbox zero, falling with open threads (0 at 20+). */
export function zeroFill(s: Snapshot): number {
  return Math.max(0, Math.min(1, 1 - s.open / 20));
}

/** "Updated 14:05"-style age, for the widget footer: under a minute "just now", else "12 min ago", "3 h ago". */
export function ageText(s: Snapshot, now: number): string {
  const a = Math.max(0, now - s.at);
  if (a < 60) return 'just now';
  if (a < 3600) return `${Math.floor(a / 60)} min ago`;
  return `${Math.floor(a / 3600)} h ago`;
}

/** Fixture for the preview route and the demo mode (relative to `now`). */
export function fixtureSnapshot(now: number): Snapshot {
  return {
    v: 1, at: now - 240, open: 7, needs_you: 2,
    needs_answer: { total: 4, unread: 2 },
    screener: { senders: 3 },
    waiting: { total: 5 },
    todos: { total: 2 },
    zero: { streak: 6, best: 11, done_today: false },
    agenda: [
      { start: now + 1800, end: now + 4500, all_day: false, title: 'Design review', where: 'Room 2' },
      { start: now + 5 * 3600, end: now + 6 * 3600, all_day: false, title: 'Call with Mara' },
      { start: now + 26 * 3600, end: now + 27 * 3600, all_day: false, title: 'Dentist' },
    ],
    top: [
      { id: '1001', from: 'Mara Lindqvist', subject: 'Contract draft, version 3', at: now - 1500, unread: true },
      { id: '1002', from: 'Jonas Weber', subject: 'Dinner on Friday?', at: now - 3 * 3600, unread: true },
      { id: '1003', from: 'Acme Billing', subject: 'Your invoice for December', at: now - 26 * 3600, unread: false },
    ],
  };
}

/** Empty state (inbox zero, no events), for the preview. */
export function zeroSnapshot(now: number): Snapshot {
  return {
    v: 1, at: now - 60, open: 0, needs_you: 0, needs_answer: { total: 0, unread: 0 },
    screener: { senders: 0 }, waiting: { total: 1 }, todos: { total: 0 },
    zero: { streak: 12, best: 12, done_today: true }, agenda: [], top: [],
  };
}
