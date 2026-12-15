import { test } from 'node:test';
import assert from 'node:assert/strict';
import { rowWho } from './who-core.ts';

const w = (name: string, addr: string, mine = false) => ({ name, addr, mine, tile: { text: name.charAt(0), ring: 'lo' as const } });
const me = w('Adam', 'me@x.example', true);

test('received rows show the sender', () => {
  assert.deepEqual(rowWho({ from: w('Ann Lee', 'ann@x.example') }),
    { label: 'Ann Lee', who: w('Ann Lee', 'ann@x.example'), avatarName: 'Ann Lee' });
  assert.equal(rowWho({ from: w('', 'ann@x.example') }).label, 'ann@x.example');
  assert.equal(rowWho({ from: me }).label, 'You');
  assert.equal(rowWho({ from: me }).avatarName, '');
});

test('sent rows show the recipients, the first one on the avatar', () => {
  const r = rowWho({ from: me, to: [w('Bob Day', 'bob@x.example')] });
  assert.equal(r.label, 'To: Bob Day');
  assert.equal(r.who.addr, 'bob@x.example');
  assert.equal(r.avatarName, 'Bob Day');
});

test('two names, then a count', () => {
  const to = [w('Bob Day', 'b@x'), w('Cleo', 'c@x'), w('Dan', 'd@x'), w('', 'e@x')];
  assert.equal(rowWho({ from: me, to: to.slice(0, 2) }).label, 'To: Bob Day, Cleo');
  assert.equal(rowWho({ from: me, to }).label, 'To: Bob Day, Cleo +2');
});

test('a note to self reads "To: You"', () => {
  const r = rowWho({ from: me, to: [me] });
  assert.equal(r.label, 'To: You');
  assert.equal(r.avatarName, '');
});

test('an empty `to` falls back to the sender', () => {
  assert.equal(rowWho({ from: w('Ann', 'a@x'), to: [] }).label, 'Ann');
});
