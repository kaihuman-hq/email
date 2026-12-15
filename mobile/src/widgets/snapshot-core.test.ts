import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  MAX, ageText, checkSnapshot, fixtureSnapshot, fromHome, inlineText, link, screenerText, streakText,
  unreadText, zeroFill, zeroSnapshot,
} from './snapshot-core.ts';
import type { Home, Thread } from '../api/types';

const NOW = 1_800_000_000;
const th = (id: string, name: string, unread = true): Thread => ({
  t: 'thread', id, subject: `S${id}`, snippet: '', at: NOW - 100, unread, n: 1, container: 'needs-answer',
  from: { name, addr: `${id}@x.example`, mine: false }, att: false, needs: true, labels: [],
  state: { todo: false, aside: false, muted: false },
} as unknown as Thread);

const home = (): Home => ({
  open: 9, needs_you: 2, handled_today: 4,
  counts: { 'needs-answer': { total: 5, unread: 3 }, waiting: { total: 2, unread: 0 } },
  zero: { streak: 3, best: 8, done_today: false },
  sync: { backfill_done: true, stored: 10, last_at: NOW },
  screener: { senders: 4, tiles: [] },
  agenda: [
    { start: NOW - 7200, end: NOW - 3600, all_day: false, title: 'over' },
    { start: NOW + 60, end: NOW + 3600, all_day: false, title: 'a' },
    { start: NOW + 7200, end: NOW + 9000, all_day: false, title: 'b' },
    { start: NOW + 9000, end: NOW + 9900, all_day: false, title: 'c' },
    { start: NOW + 9900, end: NOW + 12000, all_day: false, title: 'd' },
  ],
  sections: [
    { key: 'todo', title: 'To do', total: 1, items: [th('9', 'Nope')] },
    {
      key: 'needs-you', title: 'Needs you', total: 5, items: [
        th('1', 'Ann'),
        { t: 'stack', key: 'k', title: 'GitHub', kind: 'auto', n: 3, unread: 1, at: NOW, newest: th('2', '  ') },
        th('3', 'Cy', false), th('4', 'Dee'),
      ],
    },
  ],
} as unknown as Home);

test('fromHome maps counts, streak, agenda and top', () => {
  const s = fromHome(home(), NOW);
  assert.deepEqual(checkSnapshot(s), []);
  assert.equal(s.at, NOW);
  assert.deepEqual(s.needs_answer, { total: 5, unread: 3 });
  assert.deepEqual(s.waiting, { total: 2 });
  assert.deepEqual(s.todos, { total: 0 }); // missing count -> 0
  assert.equal(s.screener.senders, 4);
  assert.deepEqual(s.agenda.map((e) => e.title), ['a', 'b', 'c']); // ended dropped, max 3
  assert.deepEqual(s.top.map((t) => t.id), ['1', '2', '3']); // stack -> newest, max 3
  assert.equal(s.top[1].from, '2@x.example'); // blank name -> address
  assert.equal(s.top[2].unread, false);
});

test('fromHome without a needs-you section has no top', () => {
  const h = home();
  h.sections = [];
  assert.deepEqual(fromHome(h, NOW).top, []);
});

test('checkSnapshot flags shape errors', () => {
  assert.deepEqual(checkSnapshot(null), ['not an object']);
  const s = fixtureSnapshot(NOW) as unknown as Record<string, unknown>;
  assert.deepEqual(checkSnapshot(s), []);
  assert.deepEqual(checkSnapshot({ ...s, v: 2, open: '1' }), ['v', 'open']);
  assert.deepEqual(checkSnapshot({ ...s, top: [{ id: 1 }] }), ['top[0]']);
  assert.deepEqual(checkSnapshot({ ...s, agenda: new Array(MAX + 1).fill(fixtureSnapshot(NOW).agenda[0]) }), ['agenda']);
  assert.deepEqual(checkSnapshot({ ...s, zero: { streak: 1, best: 1 } }), ['zero.done_today']);
});

test('server answer shape (api_widget.rs) passes the checker', () => {
  const server = {
    v: 1, at: NOW, open: 0, needs_you: 0, needs_answer: { total: 0, unread: 0 }, screener: { senders: 0 },
    waiting: { total: 0 }, todos: { total: 0 }, zero: { streak: 0, best: 0, done_today: true },
    agenda: [{ start: NOW, end: NOW + 60, all_day: false, title: 'x', where: 'y' }],
    top: [{ id: '42', from: 'a', subject: 'b', at: NOW, unread: true }],
  };
  assert.deepEqual(checkSnapshot(server), []);
});

test('texts', () => {
  const s = fixtureSnapshot(NOW);
  assert.equal(inlineText(s), '4 need answer · 3 in Screener');
  assert.equal(inlineText(zeroSnapshot(NOW)), 'Inbox zero');
  assert.equal(unreadText(s), '2 new');
  assert.equal(unreadText(zeroSnapshot(NOW)), 'all read');
  assert.equal(screenerText(s), '3 senders to screen');
  assert.equal(screenerText({ ...s, screener: { senders: 1 } }), '1 sender to screen');
  assert.equal(screenerText(zeroSnapshot(NOW)), 'Screener clear');
  assert.equal(streakText(s), '6 days');
  assert.equal(streakText({ ...s, zero: { ...s.zero, streak: 1 } }), '1 day');
  assert.equal(streakText({ ...s, zero: { ...s.zero, streak: 0 } }), 'No streak yet');
  assert.equal(ageText(s, NOW), '4 min ago');
  assert.equal(ageText({ ...s, at: NOW - 10 }, NOW), 'just now');
  assert.equal(ageText({ ...s, at: NOW - 7300 }, NOW), '2 h ago');
});

test('zero fill and links', () => {
  assert.equal(zeroFill(zeroSnapshot(NOW)), 1);
  assert.equal(zeroFill({ ...zeroSnapshot(NOW), open: 10 }), 0.5);
  assert.equal(zeroFill({ ...zeroSnapshot(NOW), open: 40 }), 0);
  assert.equal(link.thread('a b'), 'kmail://thread/a%20b');
  assert.equal(link.needsAnswer, 'kmail://list?view=needs-answer');
});
