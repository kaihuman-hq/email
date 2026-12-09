// The one table of keyboard shortcuts: the `?` dialog and the hint bar render from it (help.ts) and
// keymap.test.ts checks it against the key handlers' source, so help cannot drift from the keys.
// `keys`: alternatives separated by ' / ', each a chord of space-separated parts ('g x', 'Shift D',
// 'Ctrl/⌘ K'); 'a…b' stands for a range of single characters ('1…6'). Calendar rows mirror the
// server's `help::CALENDAR_KEYS` (the dialog column comes from there); they are data only here.

export type When = 'any' | 'list' | 'reader' | 'compose' | 'screener' | 'zen' | 'search' | 'calendar';

export interface Key {
  keys: string;
  label: string;
  group: string;
  when: When;
}

const k = (group: string, when: When, keys: string, label: string): Key => ({ keys, label, group, when });
const nav = (w: When, keys: string, label: string) => k('Move around', w, keys, label);
const go = (keys: string, label: string) => k('Go to', 'any', keys, label);
const act = (w: When, keys: string, label: string) => k('Handle mail', w, keys, label);
const st = (keys: string, label: string) => k('Thread state', 'list', keys, label);
const cal = (keys: string, label: string) => k('Calendar', 'calendar', keys, label);
const cmp = (keys: string, label: string) => k('Compose', 'compose', keys, label);

export const KEYMAP: Key[] = [
  nav('list', 'j / k / ↓ / ↑', 'Next / previous'),
  nav('list', 'Home / End', 'First / last'),
  nav('list', 'Shift G', 'Last row (loads the remaining pages first)'),
  nav('list', 'Enter / o', 'Open conversation or stack'),
  nav('list', '→ / ←', 'Expand / collapse stack'),
  nav('list', '1…6', 'Switch container'),
  nav('list', '[ / ]', 'Overview: previous / next list'),
  nav('list', 'Tab / Shift Tab', 'Overview: next / previous list'),
  nav('list', 'Ctrl/⌘ ←↑↓→', 'Overview: move between lists'),
  nav('list', 'v', 'Toggle preview pane'),
  nav('list', 'Shift Z', 'Zen mode: this list only'),
  nav('list', 'i', 'Load blocked images'),
  nav('reader', 'u', 'Back to the list'),
  nav('reader', 'J / K', 'Next / previous message (folded ones stay folded)'),
  nav('reader', 'Enter / o', 'Open the folded message'),
  nav('reader', 'Shift E', 'Expand all messages'),
  nav('reader', 'i', 'Load blocked images'),
  nav('reader', '[ / ]', 'Done, then open the previous / next conversation'),
  nav('zen', 'Space / v', 'Peek at the conversation'),
  nav('zen', 'Esc', 'Close the peek, then leave zen'),
  nav('any', 'Esc', 'Clear selection, close the reader, step back'),
  nav('any', '/', 'Search'),
  nav('any', 'Ctrl/⌘ K / .', 'Command palette (more actions)'),
  nav('any', '?', 'This list of shortcuts'),

  go('g s', 'Screener'),
  go('g a', 'Needs answer'),
  go('g i', 'Inbox (Needs answer)'),
  go('g w', 'Waiting'),
  go('g f', 'Feed'),
  go('g r', 'Records'),
  go('g e', 'Done'),
  go('g n', 'Needs you'),
  go('g t', 'To do'),
  go('g h', 'Today'),
  go('g o', 'Overview (four lists at once)'),
  go('g x', 'To be deleted (delete proposals)'),
  go('g c', 'Sender categories'),
  go('g y', 'Inbox-zero game'),
  go('g k', 'Calendar'),
  go('g d', 'Dev'),
  go('g l', 'Go to a label'),
  go('g z', 'Zen mode: everything open but Done'),
  go('g p', 'Settings'),
  go('g ,', 'Security: passkeys, password, sessions'),

  k('Quick filters (f then…)', 'list', 'f u / f r', 'Unread / read'),
  k('Quick filters (f then…)', 'list', 'f a', 'Has attachment'),
  k('Quick filters (f then…)', 'list', 'f k', 'Known sender (you wrote to them or allowed them)'),
  k('Quick filters (f then…)', 'list', 'f t / f o', 'Last 24 h / older than 2 weeks'),
  k('Quick filters (f then…)', 'list', 'f n', 'Needs you'),
  k('Quick filters (f then…)', 'list', 'f x / f 0', 'Clear filters'),
  k('Search results (f then…)', 'search', 'f s', 'Cycle sort: newest, oldest, relevance'),
  k('Search results (f then…)', 'search', 'f u / f a / f m', 'Unread / attachments / from me'),
  k('Search results (f then…)', 'search', 'f 7 / f 3', 'Last 7 / 30 days'),
  k('Search results (f then…)', 'search', 'f i', 'Where to search (in:)'),
  k('Search results (f then…)', 'search', 'f g', 'Search Gmail itself'),
  k('Search results (f then…)', 'search', 'Tab', 'In the search box: complete an operator'),

  act('list', 'e', 'Done (whole stack on a stack head)'),
  act('reader', 'e', 'Done'),
  act('any', 'w', 'Move to Waiting'),
  act('any', 'm', 'Move to… (type to filter, ↵ picks; Tab or Shift ↵ = always for this sender)'),
  act('any', 'l', 'Label… (fuzzy pick or create)'),
  act('any', '# / Del', 'Delete (Gmail Trash; undo with z)'),
  act('any', 'n', 'Flag / unflag "needs you"'),
  act('any', 'Shift I', 'Mark read'),
  act('any', 'Shift U', 'Mark unread'),
  act('any', '!', 'Report spam (undo with z)'),
  act('any', 'z', 'Undo send while “Sending…” counts down, else the last move, label, read, delete or spam'),
  act('list', 'x', 'Select / deselect'),
  act('list', 'Shift ↓ / Shift ↑ / Shift J / Shift K', 'Extend selection'),
  act('list', '* a / * n / Ctrl/⌘ A', 'Select all / none in the list'),
  act('list', '* r / * u', 'Select read / unread'),
  act('list', 'y', 'Delete proposals: keep the thread'),
  act('list', 'Shift D', 'Delete proposals: delete all proposed'),
  act('any', 'r', 'Reply'),
  act('any', 'a', 'Reply all'),
  act('any', 'Shift F', 'Forward'),
  act('any', 'c', 'Compose'),
  act('any', 'p', 'Send to kaihuman'),
  act('list', 'Shift Y / Shift T / Shift N', 'Calendar invite on the row: accept / maybe / decline'),
  act('list', 'Shift C', 'Invite rows: swap hover buttons between calendar and mail'),
  act('any', 'Shift O', 'Unsubscribe and move to Done'),

  st('h', 'Snooze… (3h, 2d, fri 9, 2026-12-24)'),
  st('Shift H', 'Remind me if no reply…'),
  st('Shift M', 'Mute / unmute'),
  st('t', 'To do: add / put back'),
  st('s', 'Set aside / put back (starred in Gmail)'),

  k('Screener', 'screener', 'y', 'Allow the sender'),
  k('Screener', 'screener', 'b', 'Block the sender'),

  cmp('Ctrl/⌘ Enter', 'Send (then what the after-send setting says)'),
  cmp('Ctrl/⌘ Shift D', 'Send and move the thread to Done'),
  cmp('Ctrl/⌘ Shift L', 'Send and move the thread to Waiting'),
  cmp('Ctrl/⌘ Shift Enter', 'Send later: pick a time'),
  cmp('Ctrl/⌘ Shift I', 'Instant intro: reply all, introducer to Bcc'),
  cmp('Esc', 'Close the composer (the draft is kept)'),
  cmp(';name Space', 'Insert a snippet ({first}, {date})'),

  cal('g k', 'Open the calendar'),
  cal('d / w / m', 'Day / Week / Month'),
  cal('t', 'Today'),
  cal('j / k', 'Next / previous period'),
  cal('← / → / ↑ / ↓', 'Move the selection'),
  cal('Tab', 'Next event (Shift Tab: previous)'),
  cal('Enter / o', 'Open the event (month: that day)'),
  cal('e', 'Edit the selected event'),
  cal('c', 'New event at the selection'),
  cal('q', 'Quick add'),
  cal('# / Del', 'Delete the selected event'),
  cal('y / n / Shift M', 'Reply yes / no / maybe to an invitation'),
  cal('z', 'Undo the last calendar change'),
  cal('r', 'Refresh from Google'),
  cal('Esc', 'Close the popover, clear the selection'),
  cal('Ctrl/⌘ Enter', 'Editor: save (Esc cancels)'),
];

export interface Hint { keys: string; label: string }
/** The hint bar under the list; `spacer` splits left and right. */
export const HINTS: (Hint | 'spacer')[] = [
  { keys: '↓ / ↑', label: 'move' },
  { keys: 'Enter', label: 'open' },
  { keys: 'e', label: 'done' },
  { keys: 'x', label: 'select' },
  { keys: 'l', label: 'label' },
  { keys: 'm', label: 'move' },
  { keys: 'z', label: 'undo' },
  { keys: 'f u', label: 'filter' },
  'spacer',
  { keys: 'v', label: 'preview' },
  { keys: '?', label: 'all keys' },
];

/** Display form of one key part. */
export const SHOWN: Record<string, string> = { Enter: '↵', Space: 'Space' };

/** Alternatives of a `keys` string, ranges expanded; each is a list of chord parts. */
export function alternatives(keys: string): string[][] {
  const out: string[][] = [];
  for (const alt of keys.split(' / ')) {
    const m = /^(.)…(.)$/u.exec(alt);
    if (m) {
      for (let c = m[1]!.charCodeAt(0); c <= m[2]!.charCodeAt(0); c++) out.push([String.fromCharCode(c)]);
    } else out.push(alt.split(' '));
  }
  return out;
}
