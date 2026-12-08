import { test } from 'node:test';
import assert from 'node:assert/strict';
import { keyAction } from './keys-core.ts';

test('r2 D6 key table', () => {
  const rows: [string, string | null, boolean?][] = [
    ['d', 'day'], ['w', 'week'], ['m', 'month'], ['t', 'today'], ['j', 'next'], ['k', 'prev'],
    ['ArrowLeft', 'left'], ['ArrowRight', 'right'], ['ArrowUp', 'up'], ['ArrowDown', 'down'],
    ['Tab', 'tab'], ['Tab', 'shift-tab', true], ['Enter', 'open'], ['o', 'open'], ['e', 'edit'], ['c', 'new'],
    ['q', 'quick'], ['#', 'delete', true], ['Delete', 'delete'], ['Backspace', 'delete'],
    ['y', 'yes'], ['n', 'no'], ['M', 'maybe', true], ['z', 'undo'], ['r', 'refresh'], ['Escape', 'escape'],
    // fall through to the mail keys
    ['g', null], ['/', null], ['?', null], ['.', null], ['1', null], ['6', null], ['Z', null, true], ['x', null], ['a', null],
  ];
  for (const [key, want, shift] of rows) assert.equal(keyAction({ key, shift: !!shift }), want, key);
});

test('the key after g passes through (g k, g a)', () => {
  assert.equal(keyAction({ key: 'k' }, { gArmed: true }), null);
  assert.equal(keyAction({ key: 'a' }, { gArmed: true }), null);
});

test('off while typing, in a dialog, with a thread open, with modifiers', () => {
  assert.equal(keyAction({ key: 'd' }, { typing: true }), null);
  assert.equal(keyAction({ key: 'd' }, { dialog: true }), null);
  assert.equal(keyAction({ key: 'd' }, { pane: true }), null);
  assert.equal(keyAction({ key: 'k', ctrl: true }), null);
  assert.equal(keyAction({ key: 'k', meta: true }), null);
  assert.equal(keyAction({ key: 'Enter', ctrl: true }), null);
});
