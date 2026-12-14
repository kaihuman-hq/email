import { test } from 'node:test';
import assert from 'node:assert/strict';
import { redirectPath } from './intent-core.ts';

const S = 'https%3A%2F%2Fmail.example.com';

test('kmail://pair link -> /connect with s and c', () => {
  assert.equal(redirectPath(`kmail://pair?s=${S}&c=ABCD1234`), `/connect?s=${S}&c=ABCD1234`);
  assert.equal(redirectPath(`kmail:///pair?c=ABCD1234&s=${S}`), `/connect?s=${S}&c=ABCD1234`);
  assert.equal(redirectPath(`/pair?s=${S}&c=ABCD1234`), `/connect?s=${S}&c=ABCD1234`);
});
test('extra params are dropped, missing ones stay empty', () => {
  assert.equal(redirectPath(`kmail://pair?s=${S}&c=ABCD1234&x=1`), `/connect?s=${S}&c=ABCD1234`);
  assert.equal(redirectPath('kmail://pair?c=ABCD1234'), '/connect?s=&c=ABCD1234');
});
test('unknown paths pass through', () => {
  for (const p of ['/thread/42', 'kmail://thread/42', '/today', '/pair', 'kmail://pair', '/pairing?s=x&c=y', ''])
    assert.equal(redirectPath(p), p, p);
});
