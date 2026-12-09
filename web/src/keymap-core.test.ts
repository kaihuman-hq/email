import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { KEYMAP } from './keymap.ts';
import { displayKeys, effectiveKey, mapKeys, parseRemap, translateKey } from './keymap-core.ts';

const map = { done: 'd' };

test('remappable rows end in one character; ids are unique', () => {
  const rm = KEYMAP.filter((r) => r.remap);
  assert.ok(rm.length >= 40);
  for (const r of rm) assert.equal(r.keys.split(' / ')[0]!.split(' ').pop()!.length, 1, r.id);
  assert.equal(new Set(KEYMAP.map((r) => r.id)).size, KEYMAP.length);
});

test('calendar remap: own namespace, a freed original is dead, mail keys are not affected', () => {
  const m = { 'calendar:t': 'x', done: 'd' };
  assert.equal(translateKey('x', m, KEYMAP, 'calendar'), 't');
  assert.equal(translateKey('t', m, KEYMAP, 'calendar'), 'dead');
  assert.equal(translateKey('d', m, KEYMAP, 'calendar'), 'd'); // Day view stays d here
  assert.equal(translateKey('t', m, KEYMAP), 't'); // todo stays t in the lists
  assert.equal(translateKey('d', m, KEYMAP), 'e');
  const swap = { 'calendar:d': 'w', 'calendar:w': 'd' };
  assert.equal(translateKey('w', swap, KEYMAP, 'calendar'), 'd');
  assert.equal(displayKeys(KEYMAP.find((r) => r.id === 'calendar:t')!, m, KEYMAP), 'x');
  assert.equal(displayKeys(KEYMAP.find((r) => r.id === 'calendar:g k')!, { 'calendar:k': 'p' }, KEYMAP), 'g k');
});

test('f chords: second key remaps, case-insensitive, hint and help follow', () => {
  const m = { 'filter-unread': 'p' };
  assert.equal(translateKey('p', m, KEYMAP, 'f'), 'u');
  assert.equal(translateKey('P', m, KEYMAP, 'f'), 'u');
  assert.equal(translateKey('u', m, KEYMAP, 'f'), 'dead');
  assert.equal(translateKey('r', m, KEYMAP, 'f'), 'r');
  assert.equal(displayKeys(KEYMAP.find((r) => r.id === 'filter-unread')!, m, KEYMAP), 'f p');
  assert.equal(mapKeys('f u', m, KEYMAP), 'f p');
  assert.equal(mapKeys('f 0', m, KEYMAP), 'f 0');
  assert.equal(displayKeys(KEYMAP.find((r) => r.id === 'filter-clear')!, { 'filter-clear': 'z' }, KEYMAP), 'f z / f 0');
  assert.equal(translateKey('u', m, KEYMAP), 'u'); // main keys untouched
});

test('composer keys: Ctrl/⌘ Shift + letter remaps, shown upper-case', () => {
  const m = { 'compose:Ctrl/⌘ Shift D': 'k' };
  assert.equal(translateKey('K', m, KEYMAP, 'compose'), 'd');
  assert.equal(translateKey('D', m, KEYMAP, 'compose'), 'dead');
  assert.equal(translateKey('L', m, KEYMAP, 'compose'), 'l');
  assert.equal(displayKeys(KEYMAP.find((r) => r.id === 'compose:Ctrl/⌘ Shift D')!, m, KEYMAP), 'Ctrl/⌘ Shift K');
  assert.equal(effectiveKey('compose:Ctrl/⌘ Shift D', m, KEYMAP), 'k');
});

test('handlers outside islands/keys.ts translate their keys', () => {
  const rd = (f: string) => readFileSync(new URL(`./${f}`, import.meta.url), 'utf8');
  assert.match(rd('calendar/keys.ts'), /translateKey\(key, remap\(\), KEYMAP, 'calendar'\)/);
  assert.match(rd('islands/composer.ts'), /translateKey\(e\.key, remap\(\), KEYMAP, 'compose'\)/);
  assert.match(rd('filters.ts'), /translateKey\(e\.key, remap\(\), KEYMAP, 'f'\)/);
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
  // Calendar keys have their own namespace: the mail remap does not touch them.
  const cal = KEYMAP.find((r) => r.id === 'calendar:e')!;
  assert.equal(displayKeys(cal, map, KEYMAP), 'e');
});

test('parseRemap ignores junk', () => {
  assert.deepEqual(parseRemap('{"done":"d","x":"ab","y":3}'), { done: 'd' });
  assert.deepEqual(parseRemap('nope'), {});
  assert.deepEqual(parseRemap(null), {});
});

test('fold, categories, dialog and Shift G rows remap in their own namespace', () => {
  const m = { 'fold-next': 'n', 'cat-next': 'p', 'cal-dialog:1': '7', 'list:Shift G': 'q' };
  assert.equal(translateKey('n', m, KEYMAP, 'reader'), 'J');
  assert.equal(translateKey('J', m, KEYMAP, 'reader'), 'dead');
  assert.equal(translateKey('K', m, KEYMAP, 'reader'), 'K');
  assert.equal(translateKey('p', m, KEYMAP, 'categories'), 'j');
  assert.equal(translateKey('j', m, KEYMAP, 'categories'), 'dead');
  assert.equal(translateKey('j', m, KEYMAP), 'j'); // main keys untouched
  assert.equal(translateKey('7', m, KEYMAP, 'cal-dialog'), '1');
  assert.equal(translateKey('1', m, KEYMAP, 'cal-dialog'), 'dead');
  assert.equal(translateKey('q', m, KEYMAP), 'G'); // Shift G in the lists
  assert.equal(translateKey('G', m, KEYMAP), 'dead');
  assert.equal(displayKeys(KEYMAP.find((r) => r.id === 'fold-next')!, m, KEYMAP), 'n');
  assert.equal(displayKeys(KEYMAP.find((r) => r.id === 'fold-prev')!, { 'fold-prev': 'H' }, KEYMAP), 'Shift H');
  assert.equal(displayKeys(KEYMAP.find((r) => r.id === 'cat-next')!, m, KEYMAP), 'p / ↓');
  assert.equal(displayKeys(KEYMAP.find((r) => r.id === 'fold-open')!, { 'fold-open': 'p' }, KEYMAP), 'p / Enter');
  assert.equal(displayKeys(KEYMAP.find((r) => r.id === 'list:Shift G')!, m, KEYMAP), 'q');
});

test('chordTracker: the second key of g / * is inside the chord window', async () => {
  const { chordTracker } = await import('./keymap-core.ts');
  const c = chordTracker();
  assert.equal(c.step('*', 1000), false);
  assert.equal(c.step('n', 1200), true);
  assert.equal(c.step('n', 1300), false);
  assert.equal(c.step('g', 2000), false);
  assert.equal(c.step('z', 4000), false); // expired
});
