import { test } from 'node:test';
import assert from 'node:assert/strict';
import { assertionJson, attestationJson, b64urlToBytes, bytesToB64url, creationOptions, mmss, remaining, requestOptions } from './auth-core.ts';

test('b64url round trip without padding', () => {
  for (const n of [0, 1, 2, 3, 31, 32, 33]) {
    const b = new Uint8Array(n).map((_, i) => (i * 37 + 251) & 255);
    const s = bytesToB64url(b);
    assert.ok(!/[=+/]/.test(s), s);
    assert.deepEqual([...b64urlToBytes(s)], [...b]);
  }
  assert.equal(bytesToB64url(new Uint8Array([0xfb, 0xff])), '-_8');
});

test('options decode binaries', () => {
  const c = creationOptions({
    challenge: 'AAEC', rp: { id: 'localhost', name: 'Mail' },
    user: { id: 'AwQ', name: 'owner', displayName: 'Owner' },
    excludeCredentials: [{ type: 'public-key', id: 'BQY' }],
  });
  assert.deepEqual([...new Uint8Array(c.challenge as ArrayBuffer)], [0, 1, 2]);
  assert.deepEqual([...new Uint8Array(c.user.id as ArrayBuffer)], [3, 4]);
  assert.deepEqual([...new Uint8Array(c.excludeCredentials![0].id as ArrayBuffer)], [5, 6]);
  assert.equal(c.rp.id, 'localhost');
  const r = requestOptions({ challenge: 'AAEC', allowCredentials: [], userVerification: 'required' });
  assert.equal(r.userVerification, 'required');
  assert.deepEqual(r.allowCredentials, []);
});

test('credentials encode to the server JSON', () => {
  const buf = (...x: number[]) => new Uint8Array(x).buffer;
  const a = attestationJson({ id: 'AQ', rawId: buf(1), type: 'public-key', response: { clientDataJSON: buf(2), attestationObject: buf(3) } }, 'Phone');
  assert.deepEqual(a, { id: 'AQ', rawId: 'AQ', type: 'public-key', name: 'Phone', response: { clientDataJSON: 'Ag', attestationObject: 'Aw' } });
  const g = assertionJson({ id: 'AQ', rawId: buf(1), type: 'public-key', response: { clientDataJSON: buf(2), authenticatorData: buf(4), signature: buf(5), userHandle: null } });
  assert.deepEqual(g.response, { clientDataJSON: 'Ag', authenticatorData: 'BA', signature: 'BQ', userHandle: null });
});

test('remaining: whole seconds left, never below 0', () => {
  assert.equal(remaining(1_000, 400), 600);
  assert.equal(remaining(1_000, 999.2), 0);
  assert.equal(remaining(1_000, 999), 1);
  assert.equal(remaining(1_000, 1_000), 0);
  assert.equal(remaining(1_000, 5_000), 0);
  assert.equal(remaining(Number.NaN, 0), 0);
});

test('mmss: zero-padded minutes and seconds', () => {
  assert.equal(mmss(600), '10:00');
  assert.equal(mmss(61), '01:01');
  assert.equal(mmss(9), '00:09');
  assert.equal(mmss(0), '00:00');
  assert.equal(mmss(-5), '00:00');
});

test('expiry: the countdown reaches 00:00 exactly at expires', () => {
  const expires = 1_700_000_600;
  assert.equal(mmss(remaining(expires, expires - 0.5)), '00:00');
  assert.equal(mmss(remaining(expires, expires - 1)), '00:01');
});
