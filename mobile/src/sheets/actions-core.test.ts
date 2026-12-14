import { test } from 'node:test';
import assert from 'node:assert/strict';
import { topActions, listActions, todoLink, confirmText, leaves } from './actions-core.ts';

const now = new Date(2026, 11, 9, 10);
const th = (o: any = {}) => ({ t: 'thread', id: '5', subject: 'Lunch', snippet: '', at: 0, unread: false, n: 1, container: 'needs-answer',
  from: { name: 'Ann', addr: 'ann@x.example', mine: false }, att: false, needs: false, labels: [], ...o,
  state: { todo: false, aside: false, muted: false, ...(o.state ?? {}) } });
const keys = (rows: { key: string }[]) => rows.map((r) => r.key);

test('top row: Done, Later, Move, To do; Done in Done reads Back to Needs answer', () => {
  assert.deepEqual(keys(topActions(th() as any, 'needs-answer')), ['done', 'later', 'move', 'todo']);
  assert.equal(topActions(th({ container: 'done' }) as any, 'done')[0]!.a11y, 'Back to Needs answer');
  assert.equal(topActions(th({ state: { todo: true } }) as any, 'needs-answer')[3]!.label, 'Not a to-do');
});

test('list: base rows, destructive last', () => {
  const k = keys(listActions({ thread: th() as any, unsub: false }, {}, now));
  assert.deepEqual(k, ['reply_all', 'forward', 'label', 'project', 'remind', 'mute', 'needs', 'delete_after', 'rule', 'aside', 'unread', 'spam', 'trash']);
});

test('list: unsubscribe and kaihuman only when available', () => {
  const k = keys(listActions({ thread: th() as any, unsub: true }, { kaihuman_url: 'https://k.example' }, now));
  assert.ok(k.includes('unsub') && k.includes('kaihuman'));
  assert.deepEqual(k.slice(-2), ['spam', 'trash']);
});

test('states are in the labels', () => {
  const rows = listActions({ thread: th({ labels: ['A', 'B'], projects: ['Acme'], state: { muted: true, remind_at: Date.UTC(2026, 11, 10, 7) / 1000, delete_on: '2026-12-24' } }) as any, unsub: false }, {}, now);
  const by = (k: string) => rows.find((r) => r.key === k)!;
  assert.equal(by('mute').label, 'Unmute');
  assert.equal(by('mute').a11y, 'Muted, on');
  assert.equal(by('label').sub, 'A, B');
  assert.equal(by('project').sub, 'Acme');
  assert.match(by('remind').sub!, /^Tomorrow/);
  assert.equal(by('delete_after').sub, 'Deletes Thu 24 Dec');
  assert.equal(by('spam').danger, true);
  assert.equal(by('trash').danger, true);
});

test('spam view offers Not spam instead of Spam', () => {
  const k = keys(listActions({ thread: th() as any, unsub: false }, {}, now, 'spam'));
  assert.ok(k.includes('not_spam') && !k.includes('spam'));
});

test('todoLink: fragment only', () => {
  assert.equal(todoLink('https://k.example/', 'Lunch  plans', 'https://mail.example/#thread=5'),
    'https://k.example/quick-todo#text=Lunch%20plans&url=https%3A%2F%2Fmail.example%2F%23thread%3D5');
  assert.equal(todoLink('', 'x', 'kmail://t'), 'https://app.kaihuman.com/quick-todo#text=x');
});

test('confirm step: Spam, Delete and Unsubscribe only', () => {
  assert.equal(confirmText('trash'), 'Tap again to delete');
  assert.equal(confirmText('spam'), 'Tap again to mark as spam');
  assert.equal(confirmText('unsub'), 'Tap again to unsubscribe');
  assert.equal(confirmText('mute'), undefined);
});

test('leaves: ops that take the thread out of the list', () => {
  const t = th() as any;
  for (const k of ['done', 'move', 'spam', 'not_spam', 'trash', 'unsub', 'unread'] as const) assert.equal(leaves(k, t), true, k);
  for (const k of ['label', 'project', 'remind', 'needs', 'delete_after', 'aside', 'kaihuman'] as const) assert.equal(leaves(k, t), false, k);
  assert.equal(leaves('mute', t), true);
  assert.equal(leaves('mute', th({ state: { muted: true } }) as any), false);
  assert.equal(leaves('todo', t), true);
  assert.equal(leaves('todo', th({ state: { todo: true } }) as any), false);
});
