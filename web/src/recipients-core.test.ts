import { test } from 'node:test';
import assert from 'node:assert/strict';
import { hue, initial, parseList, removeAt } from './recipients-core.ts';

test('parseList reads names, addresses and quoted commas', () => {
  assert.deepEqual(parseList(''), []);
  assert.deepEqual(parseList(' , ;'), []);
  assert.deepEqual(parseList('a@x.com'), [{ name: '', addr: 'a@x.com', raw: 'a@x.com' }]);
  assert.deepEqual(parseList('Ann Lee <ann@x.com>, b@y.org; '), [
    { name: 'Ann Lee', addr: 'ann@x.com', raw: 'Ann Lee <ann@x.com>' },
    { name: '', addr: 'b@y.org', raw: 'b@y.org' },
  ]);
  assert.deepEqual(parseList('"Doe, John" <j@x.com>'), [{ name: 'Doe, John', addr: 'j@x.com', raw: '"Doe, John" <j@x.com>' }]);
  assert.deepEqual(parseList('<z@x.com>'), [{ name: '', addr: 'z@x.com', raw: '<z@x.com>' }]);
});

test('removeAt drops one entry and keeps the others as typed', () => {
  const v = 'Ann <ann@x.com>, b@y.org; "Doe, John" <j@x.com>';
  assert.equal(removeAt(v, 1), 'Ann <ann@x.com>, "Doe, John" <j@x.com>');
  assert.equal(removeAt(v, 0), 'b@y.org, "Doe, John" <j@x.com>');
  assert.equal(removeAt('a@x.com', 0), '');
  assert.equal(removeAt('a@x.com', 5), 'a@x.com');
});

test('hue matches the server avatar hue (templates.rs::hue)', () => {
  // h = 7; h = h * 31 + byte (u32 wrapping); % 360
  assert.equal(hue(''), 7);
  assert.equal(hue('a'), (7 * 31 + 97) % 360);
  const ref = (s: string) => [...new TextEncoder().encode(s)].reduce((h, b) => (Math.imul(h, 31) + b) >>> 0, 7) % 360;
  for (const s of ['ann@x.com', 'm.kanzler@example.de', 'üñí@x.com']) assert.equal(hue(s), ref(s));
  assert.ok(hue('a-long-address-that-overflows-u32@example.com') < 360);
});

test('initial is the first letter or digit, upper case', () => {
  assert.equal(initial('ann lee'), 'A');
  assert.equal(initial('"9lives"'), '9');
  assert.equal(initial(''), '?');
});
