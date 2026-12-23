import { test } from 'node:test';
import assert from 'node:assert/strict';
import { backendHeaders, buildTarget, cleanHeaders, signHeader } from './proxy-core.ts';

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

test('forwarded and proxy headers are stripped, the secret is never sent', async () => {
  const src = new Headers({ 'x-forwarded-for': '1', 'X-Forwarded-Host': 'h', forwarded: 'f', 'x-proxy-auth': 'forged', 'x-proxy-sig': 'forged', 'x-client-ip': '6.6.6.6', cookie: 'c=1' });
  const h = cleanHeaders(src);
  for (const k of ['x-forwarded-for', 'x-forwarded-host', 'forwarded', 'x-proxy-auth', 'x-proxy-sig', 'x-client-ip']) assert.equal(h.get(k), null, k);
  assert.equal(h.get('cookie'), 'c=1');
  const signed = await backendHeaders(src, B + '/mcp', 'POST', ' s3\n');
  assert.equal(signed.get('x-proxy-auth'), null);
  assert.equal(signed.get('x-client-ip'), null);
  assert.match(signed.get('x-proxy-sig') ?? '', /^t=\d+;ip=;sig=[A-Za-z0-9_-]{43}$/);
});

test('blank secret adds no signature', async () => {
  assert.equal((await backendHeaders(new Headers(), B + '/', 'GET', ' \n')).get('x-proxy-sig'), null);
  assert.equal((await backendHeaders(new Headers(), B + '/', 'GET')).get('x-proxy-sig'), null);
});

test('signature covers the client IP from cf-connecting-ip, method and path', async () => {
  const src = new Headers({ 'x-client-ip': '6.6.6.6', 'cf-connecting-ip': '160.79.104.10' });
  const h = await backendHeaders(src, B + '/mcp?x=1', 'post', 's3', 1_700_000_000_000);
  assert.equal(h.get('x-proxy-sig'), await signHeader('s3', 1_700_000_000, '160.79.104.10', 'POST', '/mcp?x=1'));
});

test('known vector (same as server/src/web/proxy_sig.rs)', async () => {
  assert.equal(await signHeader('s3', 1_700_000_000, '1.2.3.4', 'GET', '/a?b=1'), 't=1700000000;ip=1.2.3.4;sig=7mtexU7hG2nhfqx0qsWLcJwqI0wFlWvV-w9RqyPIPGE');
});
