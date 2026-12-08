import { test } from 'node:test';
import assert from 'node:assert/strict';
import { confirmText, keptText, proposedIds } from './proposals-core.ts';

test('confirm text names count and list', () => {
  assert.equal(confirmText(1, 'feed'), 'Delete the 1 conversation proposed in Feed? They go to Gmail’s Trash after the undo window.');
  assert.match(confirmText(4, 'all'), /^Delete all 4 conversations proposed in every list\?/);
});

test('proposed ids keep order, skip unproposed and duplicates', () => {
  assert.deepEqual(proposedIds([{ thrid: '3', proposed: 'from:a' }, { thrid: '4' }, { thrid: '3', proposed: 'x' }, { thrid: '5', proposed: 'y' }]), ['3', '5']);
});

test('kept text mentions the paused key', () => {
  assert.equal(keptText(1, []), 'Kept');
  assert.equal(keptText(2, ['from:a@b.example', 'stack:x']), 'Kept 2 · similar mail paused 30 days (a@b.example +1)');
});
