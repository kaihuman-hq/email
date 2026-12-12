import { test } from 'node:test';
import assert from 'node:assert/strict';
import { storedChoice, tipPos } from './home-core.ts';

test('storedChoice keeps only known values', () => {
  assert.equal(storedChoice('home-ar', '7d'), '7d');
  assert.equal(storedChoice('home-ar', 'y'), null);
  assert.equal(storedChoice('home-ar', null), null);
  assert.equal(storedChoice('nope', '7d'), null);
});

test('tipPos centers above the mark and stays in the window', () => {
  assert.deepEqual(tipPos({ left: 100, top: 200, width: 10 }, 80, 1000), { x: 105, y: 200 });
  assert.deepEqual(tipPos({ left: 0, top: 10, width: 10 }, 80, 1000), { x: 48, y: 40 });
  assert.deepEqual(tipPos({ left: 990, top: 200, width: 10 }, 80, 1000), { x: 952, y: 200 });
});
