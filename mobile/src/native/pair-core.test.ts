import { test } from 'node:test';
import assert from 'node:assert/strict';
import { normaliseBaseUrl, normaliseCode, parseManual, parseQr } from './pair-core.ts';

test('QR payload base#code', () => {
  assert.deepEqual(parseQr('https://mail.example.com#abcd1234'), { baseUrl: 'https://mail.example.com', code: 'ABCD1234' });
  assert.deepEqual(parseQr('https://mail.example.com/#ABCD-1234'), { baseUrl: 'https://mail.example.com', code: 'ABCD1234' });
});
test('QR rejects junk', () => {
  for (const t of ['', 'https://x.example', 'https://x.example#short', 'javascript:alert(1)#ABCD1234', 'ftp://x.example#ABCD1234', 'http://evil.example#ABCD1234', 'https://u:p@x.example#ABCD1234'])
    assert.equal(parseQr(t), null, t);
});
test('address normalising', () => {
  assert.equal(normaliseBaseUrl(' mail.example.com/ '), 'https://mail.example.com');
  assert.equal(normaliseBaseUrl('https://mail.example.com/app/'), 'https://mail.example.com/app');
  assert.equal(normaliseBaseUrl('localhost:8080'), 'http://localhost:8080');
  assert.equal(normaliseBaseUrl('192.168.1.5:3000'), 'http://192.168.1.5:3000');
  assert.equal(normaliseBaseUrl('http://mail.example.com'), null);
  assert.equal(normaliseBaseUrl(''), null);
});
test('code normalising', () => {
  assert.equal(normaliseCode('ab cd-12 34'), 'ABCD1234');
  assert.equal(normaliseCode('ABC'), null);
  assert.equal(normaliseCode('ABCD12345'), null);
});
test('manual', () => {
  assert.deepEqual(parseManual('mail.example.com', 'abcd 1234'), { baseUrl: 'https://mail.example.com', code: 'ABCD1234' });
  assert.equal(parseManual('mail.example.com', 'x'), null);
});
test('cleartext only for real private IPs / localhost', () => {
  for (const h of ['http://10.evil.com', 'http://localhost.evil.com', 'http://192.168.attacker.net', 'http://127.0.0.1.evil.com', 'http://300.1.1.1'])
    assert.equal(normaliseBaseUrl(h), null, h);
  assert.equal(normaliseBaseUrl('http://172.20.0.5:80'), 'http://172.20.0.5');
  assert.equal(normaliseBaseUrl('10.evil.com'), 'https://10.evil.com');
});

import { connectHref, connectPlan, parseConnect, parseLink, parsePair } from './pair-core.ts';

const LINK = 'kmail://pair?s=https%3A%2F%2Fmail.example.com&c=ABCD1234';

test('new link kmail://pair?s=&c=', () => {
  assert.deepEqual(parseLink(LINK), { baseUrl: 'https://mail.example.com', code: 'ABCD1234' });
  assert.deepEqual(parseLink('kmail:///pair?c=ABCD1234&s=https%3A%2F%2Fmail.example.com%2Fapp%2F'), { baseUrl: 'https://mail.example.com/app', code: 'ABCD1234' });
  assert.equal(parseLink('https://mail.example.com#ABCD1234'), null);
  assert.equal(parseLink('kmail://thread?s=x&c=ABCD1234'), null);
});
test('lower-case code in a link is upper-cased', () => {
  assert.deepEqual(parseLink('kmail://pair?s=https%3A%2F%2Fmail.example.com&c=abcd-1234'), { baseUrl: 'https://mail.example.com', code: 'ABCD1234' });
});
test('link: http on a public host and userinfo are refused', () => {
  assert.equal(parseLink('kmail://pair?s=http%3A%2F%2Fmail.example.com&c=ABCD1234'), null);
  assert.equal(parseLink('kmail://pair?s=https%3A%2F%2Fu%3Ap%40mail.example.com&c=ABCD1234'), null);
  assert.equal(parseLink('kmail://pair?s=https%3A%2F%2Fmail.example.com&c=short'), null);
  assert.deepEqual(parseLink('kmail://pair?s=http%3A%2F%2F192.168.1.5%3A8099&c=ABCD1234'), { baseUrl: 'http://192.168.1.5:8099', code: 'ABCD1234' });
});
test('parsePair: link, else legacy base#code', () => {
  assert.deepEqual(parsePair(LINK), { baseUrl: 'https://mail.example.com', code: 'ABCD1234' });
  assert.deepEqual(parsePair('https://mail.example.com#abcd1234'), { baseUrl: 'https://mail.example.com', code: 'ABCD1234' });
  assert.equal(parsePair('hello'), null);
});
test('parseConnect: route params (already decoded)', () => {
  assert.deepEqual(parseConnect('https://mail.example.com', 'abcd1234'), { baseUrl: 'https://mail.example.com', code: 'ABCD1234' });
  assert.equal(parseConnect(undefined, 'ABCD1234'), null);
  assert.equal(parseConnect('https://mail.example.com', undefined), null);
  assert.equal(parseConnect(['https://a.example', 'https://b.example'], 'ABCD1234'), null);
});
test('connectHref round-trips through parseConnect', () => {
  const href = connectHref({ baseUrl: 'https://mail.example.com/app', code: 'ABCD1234' });
  assert.equal(href, '/connect?s=https%3A%2F%2Fmail.example.com%2Fapp&c=ABCD1234');
});
test('connectPlan: fresh / same_server / other_server / demo', () => {
  const input = { baseUrl: 'https://mail.example.com', code: 'ABCD1234' };
  assert.equal(connectPlan(input, null), 'fresh');
  assert.equal(connectPlan(input, { kind: 'server', base: 'https://Mail.Example.com/' }), 'same_server');
  assert.equal(connectPlan(input, { kind: 'server', base: 'https://other.example' }), 'other_server');
  assert.equal(connectPlan(input, { kind: 'demo' }), 'demo');
});
