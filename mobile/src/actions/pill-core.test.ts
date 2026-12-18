import { test } from 'node:test';
import assert from 'node:assert/strict';
import { replaces, remaining, outcomeOf, countLabel, idsOf, slotOf, restoreOnFailure, type Pill } from './pill-core.ts';
import type { ActionsOut, Op } from '../api/types.ts';

const pill = (kind: Pill['kind'], until = 5000): Pill => ({ id: 1, kind, text: 'x', from: 0, until });

test('newest action replaces the pill of its slot', () => {
  assert.equal(replaces(pill('undo'), pill('undo'), 100), true);
  assert.equal(replaces(pill('error'), pill('undo'), 100), true);
  assert.equal(replaces(pill('sent'), pill('sent'), 100), true);
  assert.equal(replaces(null, pill('info'), 0), true);
});

test('two slots: sent -> send, the rest -> action', () => {
  assert.equal(slotOf('sent'), 'send');
  assert.equal(slotOf('undo'), 'action');
  assert.equal(slotOf('info'), 'action');
  assert.equal(slotOf('error'), 'action');
});

test('sent survives an action (other slot is never replaced)', () => {
  assert.equal(replaces(pill('sent'), pill('undo'), 100), false);
  assert.equal(replaces(pill('sent'), pill('error'), 100), false);
  assert.equal(replaces(pill('undo'), pill('sent'), 100), false);
});

test('info never pushes out an open action undo', () => {
  assert.equal(replaces(pill('undo'), pill('info'), 100), false);
  assert.equal(replaces(pill('info'), pill('info'), 100), true);
  assert.equal(replaces(pill('undo', 50), pill('info'), 100), true); // expired
});

test('sent ring runs 1 -> 0', () => {
  const p: Pill = { id: 1, kind: 'sent', text: 'Sent', from: 1000, until: 11000 };
  assert.equal(remaining(p, 1000), 1);
  assert.equal(remaining(p, 6000), 0.5);
  assert.equal(remaining(p, 20000), 0);
});

const out = (results: ActionsOut['results']): ActionsOut => ({ results, counts: {}, open: 0, needs_you: 0 });
const done = (id: string): Op => ({ op: 'done', ids: [id] });
const back = (id: string): Op => ({ op: 'move', ids: [id], to: 'needs-answer' });

test('outcome: undo collects every inverse in order', () => {
  const o = outcomeOf('Done', [done('1'), done('2')], out([{ ok: true, undo: [back('1')] }, { ok: true, undo: [back('2')] }]));
  assert.equal(o.kind, 'undo');
  assert.deepEqual(o.undo, [back('1'), back('2')]);
});

test('outcome: partial and total failure', () => {
  const part = outcomeOf('2 done', [done('1'), done('2')], out([{ ok: true, undo: [back('1')] }, { ok: false, error: 'x' }]));
  assert.equal(part.kind, 'error');
  assert.equal(part.text, '2 done · 1 failed');
  assert.deepEqual(part.retry, [done('2')]);
  const all = outcomeOf('Done', [done('1')], out([{ ok: false }]));
  assert.equal(all.kind, 'error');
  assert.deepEqual(all.retry, [done('1')]);
});

test('outcome without inverse is info', () => {
  assert.equal(outcomeOf('Read', [{ op: 'read', ids: ['1'] }], out([{ ok: true }])).kind, 'info');
});

test('labels and ids', () => {
  assert.equal(countLabel('Done', 1), 'Done');
  assert.equal(countLabel('Done', 5), '5 done');
  assert.deepEqual(idsOf([done('1'), { op: 'screen', addr: 'a', decision: 'allow' }, done('1'), done('3')]), ['1', '3']);
});

test('failure restores hidden rows', () => {
  const screen: Op = { op: 'screen', addr: 'a', decision: 'allow' };
  // every op failed: the whole hide set comes back
  assert.deepEqual(restoreOnFailure([screen], [screen], ['7', '8']), ['7', '8']);
  assert.deepEqual(restoreOnFailure([done('1')], [done('1')], ['9']), ['1', '9']);
  // partial: the failed ops' ids, plus hide only when a screen op failed
  assert.deepEqual(restoreOnFailure([done('1'), done('2')], [done('2')], ['9']), ['2']);
  assert.deepEqual(restoreOnFailure([done('1'), screen], [screen], ['9']), ['9']);
  assert.deepEqual(restoreOnFailure([done('1')], [], ['9']), []);
});

test('outcome carries the first suggestion; object undo is wrapped', async () => {
  const { outcomeOf, suggestLabel, acceptedText } = await import('./pill-core.ts');
  const s = { key: 'from:a', text: 'Always delete from A?', actions: [{ id: 'delete' as const }, { id: 'delete_after' as const, days: 7 }] };
  const o = outcomeOf('Deleted', [{ op: 'trash', ids: ['1'] }], {
    results: [{ ok: true, undo: { op: 'untrash', ids: ['1'] } as never, suggest: s }], counts: {}, open: 0, needs_you: 0,
  });
  assert.equal(o.kind, 'undo');
  assert.deepEqual(o.undo, [{ op: 'untrash', ids: ['1'] }]);
  assert.equal(o.suggest, s);
  assert.equal(suggestLabel(s.actions[0], true), 'Yes');
  assert.equal(suggestLabel(s.actions[1], false), '7 days');
  assert.equal(suggestLabel({ id: 'move', to: 'paper-trail' }, false), 'Records');
  assert.equal(acceptedText(0), 'Rule saved');
  assert.equal(acceptedText(3), 'Rule saved · applied to 3');
});
