import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DELAYS, retryable, withRetry } from './net.ts';

test('retry only on network errors and 502-504', () => {
  assert.equal(retryable('network'), true);
  for (const s of [502, 503, 504]) assert.equal(retryable(s), true);
  for (const s of [200, 400, 401, 403, 404, 409, 422, 500, 501]) assert.equal(retryable(s), false);
});

const fakeRes = (status: number) => ({ status, ok: status >= 200 && status < 300 }) as Response;

test('3 retries after the first try (0.5 / 1.5 / 4 s), then give up', async () => {
  const waits: number[] = [];
  let calls = 0;
  const r = await withRetry(async () => { calls++; return fakeRes(503); }, async (ms) => { waits.push(ms); });
  assert.equal(calls, 4);
  assert.deepEqual(waits, [...DELAYS]);
  assert.deepEqual(DELAYS, [500, 1500, 4000]);
  assert.equal(r?.status, 503);
});

test('a network error is retried and then succeeds', async () => {
  let calls = 0;
  const r = await withRetry(async () => { if (++calls < 3) throw new TypeError('Failed to fetch'); return fakeRes(200); }, async () => {});
  assert.equal(calls, 3);
  assert.equal(r?.ok, true);
});

test('no retry on 4xx', async () => {
  let calls = 0;
  const r = await withRetry(async () => { calls++; return fakeRes(409); }, async () => {});
  assert.equal(calls, 1);
  assert.equal(r?.status, 409);
});

test('network errors to the end give undefined', async () => {
  let calls = 0;
  const r = await withRetry(async () => { calls++; throw new TypeError('offline'); }, async () => {});
  assert.equal(calls, 4);
  assert.equal(r, undefined);
});

test('own actions are remembered for 3 s', async () => {
  const { Recent } = await import('./net.ts');
  const own = new Recent(3000);
  own.add('7', 1000);
  assert.equal(own.has('7', 3999), true);
  assert.equal(own.has('7', 4000), false);
  assert.equal(own.has('8', 1000), false);
  assert.equal(own.all(['7'], 2000), true);
  assert.equal(own.all(['7', '8'], 2000), false);
  assert.equal(own.all([], 2000), false);
});
