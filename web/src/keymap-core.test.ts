import { test } from 'node:test';
import assert from 'node:assert/strict';
import { KEYMAP } from './keymap.ts';
import { displayKeys, effectiveKey, mapKeys, parseRemap, translateKey } from './keymap-core.ts';

const map = { done: 'd' };

test('remappable rows are single keys with unique ids', () => {
  const rm = KEYMAP.filter((r) => r.remap);
  assert.ok(rm.length >= 15);
  for (const r of rm) assert.equal(r.keys.split(' / ')[0]!.length, 1, r.id);
});

test('a remapped target acts as the original, the freed original does nothing', () => {
  assert.equal(translateKey('d', map, KEYMAP), 'e');
  assert.equal(translateKey('e', map, KEYMAP), 'dead');
  assert.equal(translateKey('w', map, KEYMAP), 'w');
  assert.equal(translateKey('e', {}, KEYMAP), 'e');
});

test('a swap works both ways', () => {
  const swap = { done: 'w', waiting: 'e' };
  assert.equal(translateKey('w', swap, KEYMAP), 'e');
  assert.equal(translateKey('e', swap, KEYMAP), 'w');
});

test('help and hints show the remapped key', () => {
  assert.equal(effectiveKey('done', map, KEYMAP), 'd');
  assert.equal(effectiveKey('waiting', map, KEYMAP), 'w');
  const reader = KEYMAP.find((r) => r.id === 'reader:e')!;
  assert.equal(displayKeys(reader, map, KEYMAP), 'd');
  assert.equal(mapKeys('↓ / ↑', map, KEYMAP), '↓ / ↑');
  assert.equal(mapKeys('e', map, KEYMAP), 'd');
  const cal = KEYMAP.find((r) => r.id === 'calendar:e')!;
  assert.equal(displayKeys(cal, map, KEYMAP), 'e'); // calendar keys are not remapped
});

test('parseRemap ignores junk', () => {
  assert.deepEqual(parseRemap('{"done":"d","x":"ab","y":3}'), { done: 'd' });
  assert.deepEqual(parseRemap('nope'), {});
  assert.deepEqual(parseRemap(null), {});
});
