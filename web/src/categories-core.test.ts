import { test } from 'node:test';
import assert from 'node:assert/strict';
import { clampIndex, digitCategory, keyAction, pressedIn, searchHash, setBody, toastText } from './categories-core.ts';

test('digits map to categories, 0 is other', () => {
  assert.equal(digitCategory('Digit1'), 'finance');
  assert.equal(digitCategory('Digit0'), 'other');
  assert.equal(digitCategory('Numpad4'), 'dev');
  assert.equal(digitCategory('KeyA'), null);
});

test('key actions', () => {
  assert.deepEqual(keyAction({ key: '!', code: 'Digit1', shiftKey: true }), { kind: 'set', category: 'finance', domain: true });
  assert.deepEqual(keyAction({ key: '2', code: 'Digit2', shiftKey: false }), { kind: 'set', category: 'shopping', domain: false });
  assert.deepEqual(keyAction({ key: 'j', code: 'KeyJ', shiftKey: false }), { kind: 'move', delta: 1 });
  assert.equal(keyAction({ key: 'J', code: 'KeyJ', shiftKey: true }), null);
  assert.deepEqual(keyAction({ key: 'u', code: 'KeyU', shiftKey: false }), { kind: 'clear' });
  assert.equal(keyAction({ key: 'q', code: 'KeyQ', shiftKey: false }), null);
});

test('clamp, toast, body, hash', () => {
  assert.equal(clampIndex(5, 3), 2);
  assert.equal(clampIndex(-1, 3), 0);
  assert.equal(clampIndex(0, 0), -1);
  assert.equal(toastText('finance', ['ann@x.example']), 'Finance · ann@x.example');
  assert.equal(toastText('clear', ['a', 'b']), 'Cleared · 2 senders');
  assert.equal(setBody(['a@x.example', '@y.example'], 'news', 'none', ''), 'pattern=a%40x.example&pattern=%40y.example&category=news&cat=none&q=');
  assert.equal(searchHash('a@x.example'), '#search?q=from%3Aa%40x.example');
});

test('fix3: a button copy is pressed only for a manual category', () => {
  assert.equal(pressedIn('finance', { cat: 'finance', source: 'manual' }), true);
  assert.equal(pressedIn('finance', { cat: 'finance', source: 'auto' }), false);
  assert.equal(pressedIn('news', { cat: 'finance', source: 'manual' }), false);
  assert.equal(pressedIn('news', {}), false);
});
