import { test } from 'node:test';
import assert from 'node:assert/strict';
import { uploads, waitText } from './upload-core.ts';

test('no uploads in flight: send at once', async () => {
  const u = uploads();
  assert.equal(u.busy(), false);
  assert.deepEqual(await u.settled(), { ok: true, failed: 0 });
});

test('send waits for uploads, then goes', async () => {
  const u = uploads();
  u.start(3);
  u.one(true);
  assert.equal(u.busy(), true);
  assert.equal(waitText(u.state()), 'Waiting for uploads (1 of 3)…');
  let done: unknown = null;
  const w = u.settled().then((r) => { done = r; });
  u.one(true);
  await Promise.resolve();
  assert.equal(done, null);
  u.one(true);
  await w;
  assert.deepEqual(done, { ok: true, failed: 0 });
  assert.equal(u.busy(), false);
});

test('a failed upload while waiting stops the send', async () => {
  const u = uploads();
  u.start(2);
  const w = u.settled();
  u.one(false);
  u.one(true);
  assert.deepEqual(await w, { ok: false, failed: 1 });
});

test('a failure before Send was asked does not stop a later send', async () => {
  const u = uploads();
  u.start(1);
  u.one(false); // reported by its own pill, the file is not in the form
  u.start(1);
  const w = u.settled();
  u.one(true);
  assert.deepEqual(await w, { ok: true, failed: 0 });
});

test('a second batch while waiting extends the wait', async () => {
  const u = uploads();
  u.start(1);
  const w = u.settled();
  u.start(1);
  u.one(true);
  assert.equal(u.busy(), true);
  u.one(true);
  assert.deepEqual(await w, { ok: true, failed: 0 });
  assert.equal(waitText(u.state()), 'Waiting for uploads (2 of 2)…');
});
