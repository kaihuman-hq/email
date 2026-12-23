import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { SweepBatch } from '../api/types-zero.ts';
import {
  actionLabel, back, choiceKey, deck, estimate, headline, opFor, pillText, restored, start, take, todayLine,
} from './sweep-core.ts';

const b = (id: string, ids: string[], extra: Partial<SweepBatch> = {}): SweepBatch => ({
  id, source: 'notice', title: id, count: ids.length, unread: ids.length, why: '', ids, sample: [],
  avatar: { addr: `${id}@x.example`, name: id }, suggest: { action: 'done' }, alts: [], ...extra,
});

test('estimate: under a minute, about N min', () => {
  assert.equal(estimate(0), 'under a minute');
  assert.equal(estimate(45), 'under a minute');
  assert.equal(estimate(90), 'about 2 min');
  assert.equal(estimate(600), 'about 10 min');
});

test('headline counts batches and mails', () => {
  assert.equal(headline({ batches: [b('a', ['1']), b('b', ['2', '3'])], total: 41, est_seconds: 90, setup: { notice_rules: false, feed_expire: false } }),
    '2 batches · 41 mails · about 2 min');
  assert.equal(headline({ batches: [b('a', ['1'])], total: 1, est_seconds: 15, setup: { notice_rules: false, feed_expire: false } }),
    '1 batch · 1 mail · under a minute');
  assert.equal(todayLine(6, 90), '6 batches · ~2 min');
});

test('actionLabel names every action', () => {
  assert.equal(actionLabel({ action: 'done' }), 'Done');
  assert.equal(actionLabel({ action: 'delete' }), 'Delete');
  assert.equal(actionLabel({ action: 'delete_after', days: 7 }), 'Delete after 7 days');
  assert.equal(actionLabel({ action: 'delete_after', days: 1 }), 'Delete after 1 day');
  assert.equal(actionLabel({ action: 'move', to: 'feed' }), 'Move to Feed');
  assert.equal(actionLabel({ action: 'move', to: 'paper-trail' }), 'Move to Records');
  assert.equal(actionLabel({ action: 'unsub_delete' }), 'Unsubscribe + delete');
  assert.equal(actionLabel({ action: 'snooze' }), 'Snooze 1 week');
  assert.equal(actionLabel({ action: 'keep' }), 'Keep');
  assert.equal(choiceKey({ action: 'delete_after', days: 7 }), 'delete_after:7');
});

test('opFor: batch op with the choice fields and rule flag; snooze gets a week', () => {
  const x = b('notice:from:s', ['1', '2'], { suggest: { action: 'move', to: 'feed' }, rule: { key: 'from:s', text: 'Always', action: { type: 'archive' } } });
  assert.deepEqual(opFor(x, { action: 'move', to: 'feed' }, true, 1000),
    { op: 'sweep', batch: 'notice:from:s', ids: ['1', '2'], action: 'move', to: 'feed', rule: true });
  assert.deepEqual(opFor(x, { action: 'delete_after', days: 7 }, false, 1000),
    { op: 'sweep', batch: 'notice:from:s', ids: ['1', '2'], action: 'delete_after', days: 7 });
  assert.deepEqual(opFor(b('t', ['9']), { action: 'snooze' }, true, 1000),
    { op: 'sweep', batch: 't', ids: ['9'], action: 'snooze', until: 1000 + 7 * 86400 });
  assert.equal(opFor(x, { action: 'keep' }, true, 0).rule, undefined, 'keep never saves a rule');
  const y = b('n', ['1'], { suggest: { action: 'move', to: 'feed' }, rule: { key: 'from:s', text: 'Always', action: { type: 'archive' } } });
  assert.equal(opFor(y, { action: 'delete' }, true, 0).rule, undefined, 'an alternative never saves the rule');
  assert.equal(opFor(y, { action: 'move', to: 'feed' }, true, 0).rule, true);
});

test('pillText', () => {
  assert.equal(pillText(b('Stripe', ['1', '2']), { action: 'move', to: 'feed' }), 'Stripe · 2 to Feed');
  assert.equal(pillText(b('Codes', ['1']), { action: 'delete' }), 'Codes · deleted');
  assert.equal(pillText(b('Old', ['1', '2', '3']), { action: 'done' }), 'Old · 3 done');
  assert.equal(pillText(b('T', ['1']), { action: 'keep' }), 'T · skipped');
});

test('deck: take, back, restore', () => {
  const batches = [b('a', ['1']), b('b', ['2']), b('c', ['3'])];
  let s = start(batches);
  assert.deepEqual(deck(s).map((x) => x.id), ['a', 'b', 'c']);
  s = take(s, 'a');
  s = take(s, 'b');
  assert.deepEqual(deck(s).map((x) => x.id), ['c']);
  assert.equal(s.handled, 2);
  // Undo of b (its ids come back) puts b on top again
  s = restored(s, ['2']);
  assert.deepEqual(deck(s).map((x) => x.id), ['b', 'c']);
  assert.equal(s.handled, 1);
  // ids of no taken batch change nothing
  assert.equal(restored(s, ['42']), s);
  s = back(s);
  assert.deepEqual(deck(s).map((x) => x.id), ['a', 'b', 'c']);
  assert.equal(back(s), s, 'nothing to go back to');
});

test('start keeps taken batches out after a refetch', () => {
  let s = start([b('a', ['1']), b('b', ['2'])]);
  s = take(s, 'a');
  s = start([b('a', ['1']), b('b', ['2']), b('d', ['4'])], s);
  assert.deepEqual(deck(s).map((x) => x.id), ['b', 'd']);
  assert.equal(s.handled, 1);
  // a refetch without the taken batch keeps it for undo
  s = start([b('b', ['2'])], s);
  assert.deepEqual(deck(s).map((x) => x.id), ['b']);
  assert.deepEqual(deck(restored(s, ['1'])).map((x) => x.id), ['a', 'b']);
});

test('card words', async () => {
  const { sourceLabel, countLine, rightHint } = await import('./sweep-core.ts');
  assert.equal(sourceLabel('superseded'), 'Replaced by newer');
  assert.equal(countLine(b('x', ['1', '2'], { count: 5, unread: 4 })), '5 mails · 4 unread');
  assert.equal(countLine(b('x', ['1'], { count: 1, unread: 0 })), '1 mail');
  assert.equal(rightHint(b('x', ['1'], { suggest: { action: 'move', to: 'feed' } })), 'Move to Feed  →');
});

test('setupIn keeps the picked kinds in order and the expiry only when offered', async () => {
  const { setupIn, NOTICE_KINDS } = await import('./sweep-core.ts');
  assert.equal(NOTICE_KINDS.length, 6);
  assert.deepEqual(setupIn({ kinds: ['receipt', 'code'], feed: true }, { notice_rules: true, feed_expire: true }),
    { notice_rules: ['code', 'receipt'], feed_expire_days: 7, records_expire_days: 30 });
  assert.deepEqual(setupIn({ kinds: ['code'], feed: true }, { notice_rules: false, feed_expire: false }), { notice_rules: [] });
  assert.deepEqual(setupIn({ kinds: [], feed: false }, { notice_rules: true, feed_expire: true }), { notice_rules: [] });
});
