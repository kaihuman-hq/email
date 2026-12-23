import { test } from 'node:test';
import assert from 'node:assert/strict';
import { actBody, actionLabel, doneText, estimateText, headText, keyAction, nextFocus, sweepHints, HINT_IDS, UndoStack } from './sweep-core.ts';
import keymap from './keymap.json' with { type: 'json' };

test('estimate text', () => {
  assert.equal(estimateText(0), 'under a minute');
  assert.equal(estimateText(45), 'under a minute');
  assert.equal(estimateText(90), 'about 2 min');
  assert.equal(estimateText(600), 'about 10 min');
});

test('head text counts batches and mails', () => {
  assert.equal(headText(6, 41, 90), '6 batches · 41 mails · about 2 min');
  assert.equal(headText(1, 1, 15), '1 batch · 1 mail · under a minute');
});

test('keys map to sweep actions', () => {
  assert.deepEqual(keyAction('Enter'), { kind: 'act', action: 'suggest' });
  assert.deepEqual(keyAction('e'), { kind: 'act', action: 'suggest' });
  assert.deepEqual(keyAction('#'), { kind: 'act', action: 'delete' });
  assert.deepEqual(keyAction('d'), { kind: 'act', action: 'done' });
  assert.deepEqual(keyAction('m'), { kind: 'act', action: 'move' });
  assert.deepEqual(keyAction('u'), { kind: 'act', action: 'unsub_delete' });
  assert.deepEqual(keyAction('s'), { kind: 'act', action: 'keep' });
  assert.deepEqual(keyAction('ArrowRight'), { kind: 'act', action: 'keep' });
  assert.deepEqual(keyAction('r'), { kind: 'rule' });
  assert.deepEqual(keyAction('j'), { kind: 'move', delta: 1 });
  assert.deepEqual(keyAction('ArrowUp'), { kind: 'move', delta: -1 });
  assert.deepEqual(keyAction(' '), { kind: 'expand' });
  assert.deepEqual(keyAction('z'), { kind: 'undo' });
  assert.equal(keyAction('x'), null);
});

test('focus after act stays at the index, clamps, ends at -1', () => {
  assert.equal(nextFocus(['a', 'b', 'c'], 'a'), 0);
  assert.equal(nextFocus(['a', 'b', 'c'], 'c'), 1);
  assert.equal(nextFocus(['a'], 'a'), -1);
  assert.equal(nextFocus(['a', 'b'], 'zz'), 0);
});

test('undo stack is last in, first out and capped', () => {
  const u = new UndoStack<number>(2);
  u.push(1); u.push(2); u.push(3);
  assert.equal(u.size, 2);
  assert.equal(u.pop(), 3);
  assert.equal(u.pop(), 2);
  assert.equal(u.pop(), undefined);
});

test('act body resolves the suggested action and carries rule / days / to', () => {
  const b = { id: 'notice:from:x', ids: [1, 2], suggest: { action: 'move', to: 'feed' } };
  assert.deepEqual(actBody(b, 'suggest', true), { batch: 'notice:from:x', ids: '1,2', action: 'move', to: 'feed', rule: '1' });
  assert.deepEqual(actBody(b, 'delete', false), { batch: 'notice:from:x', ids: '1,2', action: 'delete', rule: '0' });
  assert.deepEqual(actBody({ id: 'p', ids: [3], suggest: { action: 'delete_after', days: 7 } }, 'suggest', false),
    { batch: 'p', ids: '3', action: 'delete_after', days: '7', rule: '0' });
  assert.deepEqual(actBody(b, 'move', false), { batch: 'notice:from:x', ids: '1,2', action: 'move', to: 'feed', rule: '0' });
});

test('labels and done text', () => {
  assert.equal(actionLabel({ action: 'move', to: 'feed' }), 'Move to Feed');
  assert.equal(actionLabel({ action: 'move', to: 'paper-trail' }), 'Move to Records');
  assert.equal(actionLabel({ action: 'delete_after', days: 7 }), 'Delete after 7 days');
  assert.equal(actionLabel({ action: 'unsub_delete' }), 'Unsubscribe + delete');
  assert.equal(actionLabel({ action: 'keep' }), 'Keep');
  assert.equal(doneText('Stripe', 5, { action: 'done' }), 'Stripe: 5 done');
  assert.equal(doneText('Stripe', 1, { action: 'delete' }), 'Stripe: 1 deleted');
  assert.equal(doneText('Stripe', 3, { action: 'keep' }), 'Stripe: kept for today');
  assert.equal(doneText('Stripe', 3, { action: 'move', to: 'feed' }), 'Stripe: 3 moved to Feed');
});

test('sweep hints come from the key table rows of the Sweep view', () => {
  const rows = keymap as { id: string; keys: string; when: string }[];
  const hints = sweepHints(rows, (r) => r.keys);
  assert.equal(hints.length, HINT_IDS.length, 'every hint id is a sweep row of keymap.json');
  assert.deepEqual(hints[0], { keys: 'Enter / e', label: 'suggested' });
  assert.ok(hints.every((h) => keyAction(h.keys.split(' / ')[0] === 'Space' ? ' ' : h.keys.split(' / ')[0]!)));
  // Rows of other views are never taken, and the remap goes through keysOf.
  assert.deepEqual(sweepHints([{ id: 'sweep:#', when: 'list', keys: '#' }], (r) => r.keys), []);
  assert.deepEqual(sweepHints(rows, (r) => (r.id === 'sweep:d' ? 'q' : r.keys))[2], { keys: 'q', label: 'done' });
});
