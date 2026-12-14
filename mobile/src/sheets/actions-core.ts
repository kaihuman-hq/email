// Thread actions sheet (pure): the four big buttons on top and the list under them, built from the
// thread's state (labels say the state: "Muted, on"). Destructive rows come last, never first.
import type { Config, Thread, View2 } from '../api/types.ts';
import { formatDay, formatFuture } from '../when-core.ts';

export type ActKey =
  | 'done' | 'later' | 'move' | 'todo' | 'reply_all' | 'forward' | 'label' | 'project' | 'remind' | 'mute' | 'needs'
  | 'delete_after' | 'rule' | 'unsub' | 'kaihuman' | 'aside' | 'unread' | 'spam' | 'not_spam' | 'trash';
export interface ActRow { key: ActKey; label: string; a11y: string; sub?: string; danger?: boolean; icon?: string }

const row = (key: ActKey, label: string, o: Partial<ActRow> = {}): ActRow => ({ key, label, a11y: o.sub ? `${label}, ${o.sub}` : label, ...o });

export function topActions(t: Thread, view: View2): ActRow[] {
  const inDone = view === 'done';
  return [
    row('done', inDone ? 'Undone' : 'Done', { a11y: inDone ? 'Back to Needs answer' : 'Done', icon: 'check' }),
    row('later', 'Later', { icon: 'clock' }),
    row('move', 'Move', { icon: 'move' }),
    row('todo', t.state.todo ? 'Not a to-do' : 'To do', { icon: 'todo' }),
  ];
}

export function listActions(doc: { thread: Thread; unsub?: boolean }, cfg: Partial<Pick<Config, 'kaihuman_url'>>, now: Date, view?: View2): ActRow[] {
  const t = doc.thread;
  const s = t.state;
  const out: ActRow[] = [
    row('reply_all', 'Reply all'),
    row('forward', 'Forward'),
    row('label', 'Label…', t.labels.length ? { sub: t.labels.join(', ') } : {}),
    row('project', 'Project…', t.projects?.length ? { sub: t.projects.join(', ') } : {}),
    row('remind', s.remind_at ? 'Change reminder' : 'Remind me…', s.remind_at ? { sub: formatFuture(new Date(s.remind_at * 1000), now) } : {}),
    row('mute', s.muted ? 'Unmute' : 'Mute', { a11y: s.muted ? 'Muted, on' : 'Muted, off' }),
    row('needs', t.needs ? 'Not needed from you' : 'Needs you', { a11y: t.needs ? 'Needs you, on' : 'Needs you, off' }),
    row('delete_after', s.delete_on ? 'Change deletion' : 'Delete in…', s.delete_on
      ? { sub: `Deletes ${formatDay(s.delete_on, now)}`, a11y: `Delete in, deletes ${formatDay(s.delete_on, now, true)}` } : {}),
    row('rule', 'Create rule…'),
  ];
  if (doc.unsub) out.push(row('unsub', 'Unsubscribe'));
  if (cfg.kaihuman_url) out.push(row('kaihuman', 'Todo in kaihuman'));
  out.push(row('aside', s.aside ? 'Put back' : 'Set aside'), row('unread', 'Mark unread'));
  out.push(view === 'spam' ? row('not_spam', 'Not spam') : row('spam', 'Spam', { danger: true }));
  out.push(row('trash', 'Delete', { danger: true }));
  return out;
}

/** "Todo in kaihuman" link (port of web/src/kaihuman-core.ts): data in the fragment, never the query. */
export function todoLink(appUrl: string, subject: string, threadUrl: string): string {
  const base = (appUrl.trim() || 'https://app.kaihuman.com').replace(/\/+$/, '');
  const text = subject.replace(/\s+/g, ' ').trim().slice(0, 500);
  const parts: string[] = [];
  if (text) parts.push(`text=${encodeURIComponent(text)}`);
  if (/^https?:\/\//i.test(threadUrl)) parts.push(`url=${encodeURIComponent(threadUrl)}`);
  return `${base}/quick-todo${parts.length ? `#${parts.join('&')}` : ''}`;
}

const CONFIRM: Partial<Record<ActKey, string>> = {
  trash: 'Tap again to delete', spam: 'Tap again to mark as spam', unsub: 'Tap again to unsubscribe',
};
/** Rows that need a second tap (destructive or not undoable); undefined = act at once. */
export const confirmText = (key: ActKey): string | undefined => CONFIRM[key];

/** Whether the action takes the open thread out of its list (the reader moves on after it). */
export function leaves(key: ActKey, t: Thread): boolean {
  switch (key) {
    case 'done': case 'move': case 'spam': case 'not_spam': case 'trash': case 'unsub': case 'unread': return true;
    case 'mute': return !t.state.muted;
    case 'todo': return !t.state.todo;
    default: return false;
  }
}
