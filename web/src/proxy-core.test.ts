import { test } from 'node:test';
import assert from 'node:assert/strict';
import { buildTarget, cleanHeaders } from './proxy-core.ts';

const B = 'https://backend.example';

test('tricky paths stay on the backend origin', () => {
  for (const p of ['//evil.example/', '/\\evil', '/%2f%2fevil', '/@evil.example', '/a/../../x']) {
    const t = buildTarget('https://site.example' + p, B);
    assert.ok(t, p);
    assert.equal(new URL(t).origin, B, p);
  }
});

test('path and query are kept', () => {
  assert.equal(buildTarget('https://site.example/view/x?a=1&b=2', B), B + '/view/x?a=1&b=2');
});

test('foreign origin result is rejected (null => 400)', () => {
  assert.equal(buildTarget('https://site.example/x', 'not a url'), null);
});

test('secret is trimmed; blank secret adds nothing', () => {
  assert.equal(cleanHeaders(new Headers(), ' s3\n').get('x-proxy-auth'), 's3');
  assert.equal(cleanHeaders(new Headers(), ' \n').get('x-proxy-auth'), null);
});

test('forwarded headers are stripped, secret added', () => {
  const h = cleanHeaders(new Headers({ 'x-forwarded-for': '1', 'X-Forwarded-Host': 'h', forwarded: 'f', 'x-proxy-auth': 'forged', cookie: 'c=1' }), 's3');
  assert.equal(h.get('x-forwarded-for'), null);
  assert.equal(h.get('x-forwarded-host'), null);
  assert.equal(h.get('forwarded'), null);
  assert.equal(h.get('x-proxy-auth'), 's3');
  assert.equal(h.get('cookie'), 'c=1');
  assert.equal(cleanHeaders(new Headers({ 'x-proxy-auth': 'forged' })).get('x-proxy-auth'), null);
});

test('x-client-ip: inbound value dropped, set from cf-connecting-ip', () => {
  const forged = cleanHeaders(new Headers({ 'x-client-ip': '6.6.6.6', 'X-Client-IP': '6.6.6.7' }), 's3');
  assert.equal(forged.get('x-client-ip'), null);
  const h = cleanHeaders(new Headers({ 'x-client-ip': '6.6.6.6', 'cf-connecting-ip': '160.79.104.10' }), 's3');
  assert.equal(h.get('x-client-ip'), '160.79.104.10');
});
