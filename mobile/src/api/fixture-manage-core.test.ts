import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { manage, type ManageSeed } from './fixture-manage-core.ts';
import type { FixtureCtx } from './fixture-core.ts';

const rd = (f: string) => JSON.parse(readFileSync(new URL(`../../fixtures/${f}.json`, import.meta.url), 'utf8'));
const seed = (): ManageSeed => ({
  activity: rd('activity'), projects: rd('projects'), contacts: rd('project-contacts'), rules: rd('rules'),
  senderRules: rd('sender-rules'), outbox: rd('outbox'), signatures: rd('signatures'),
});
const ctx = { now: () => 1765700000, data: { identities: rd('identities') } } as unknown as FixtureCtx;
const mk = () => manage(ctx, seed());
const code = (e: unknown) => (e as { code?: string }).code;

test('activity and project reads', async () => {
  const m = mk();
  assert.equal((await m.activity(0, '7d')).heat.days.length, 371);
  const l = await m.projects.list();
  assert.ok(l.items.some((p) => p.name === 'Acme'));
  assert.equal((await m.projects.contacts('Acme')).items.length, 3);
  assert.deepEqual((await m.projects.contacts('Nope')).items, []);
});
test('create and rename project, case-insensitive conflict', async () => {
  const m = mk();
  const { project } = await m.projects.create('Garden');
  assert.equal(project.threads, 0);
  await assert.rejects(m.projects.create('acme'), (e) => code(e) === 'conflict');
  await assert.rejects(m.projects.rename('Garden', 'HOME MOVE'), (e) => code(e) === 'conflict');
  const r = await m.projects.rename('Acme', 'Acme Corp');
  assert.equal(r.project.name, 'Acme Corp');
  assert.equal((await m.projects.contacts('Acme Corp')).items.length, 3);
  assert.ok((await m.projects.list()).items.some((p) => p.name === 'Garden'));
  assert.equal((await m.projects.rename('Garden', 'GARDEN')).project.name, 'GARDEN');
});
test('rules: toggle, move renumbers, update, delete', async () => {
  const m = mk();
  assert.equal((await m.rules.state('1', { enabled: false })).enabled, false);
  // position = 1-based rank, as the server's smart_rules::move_to
  await m.rules.state('1', { position: 2 });
  assert.deepEqual((await m.rules.list()).smart.map((r) => r.id), ['2', '1', '3', '4']);
  await m.rules.state('1', { position: 1 });
  await m.rules.state('4', { position: 1 });
  const l = (await m.rules.list()).smart;
  assert.deepEqual(l.map((r) => r.id), ['4', '1', '2', '3']);
  assert.deepEqual(l.map((r) => r.position), [0, 1, 2, 3]);
  const u = await m.rules.update('2', { name: 'Renamed', enabled: true, conditions: l[2].conditions, actions: [{ type: 'archive' }] });
  assert.equal(u.name, 'Renamed');
  assert.equal(u.position, 2);
  await m.rules.del('4');
  const after = (await m.rules.list()).smart;
  assert.deepEqual(after.map((r) => [r.id, r.position]), [['1', 0], ['2', 1], ['3', 2]]);
  await assert.rejects(m.rules.del('99'), (e) => code(e) === 'not_found');
});
test('sender rules filter by q', async () => {
  const m = mk();
  assert.equal((await m.senderRules()).items.length, 8);
  assert.deepEqual((await m.senderRules('ACME')).items.map((r) => r.addr), ['ana@acme.example', 'ben@acme.example']);
});
test('outbox: send now, discard, refile, resend prefill', async () => {
  const m = mk();
  const re = await m.outbox.resend('502');
  assert.equal(re.from, 'me@kaihuman.example');
  assert.equal(re.to.length, 3);
  assert.equal(re.subject, 'Contract draft');
  assert.equal(re.mode, 'new');
  await m.outbox.sendNow('501');
  await m.outbox.discard('502');
  assert.deepEqual(await m.outbox.refile('503'), { filed: true });
  assert.deepEqual(await m.outbox.get(), { scheduled: [], failed: [], unfiled: [] });
  await assert.rejects(m.outbox.discard('502'), (e) => code(e) === 'not_found');
});
test('prefs merge, unknown key rejected', async () => {
  const m = mk();
  const p = await m.prefsPut({ after_send: 'done', undo_seconds: 20 });
  assert.equal(p.after_send, 'done');
  assert.equal(p.start, 'today');
  await assert.rejects(m.prefsPut({ keymap: {} } as never), (e) => code(e) === 'bad_pref');
});
test('prefs: stored demo prefs load, a change is saved and read back', async () => {
  let saved: Record<string, unknown> | undefined;
  const m = manage(ctx, { ...seed(), prefs: { after_send: 'waiting' }, savePrefs: (p) => { saved = p; } });
  assert.equal((await m.prefsGet()).after_send, 'waiting');
  await m.prefsPut({ after_send: 'done' });
  assert.equal(saved?.after_send, 'done');
  assert.equal((await m.prefsGet()).after_send, 'done');
});
test('signatures put replaces or adds; sync problems resolve', async () => {
  const m = mk();
  await m.signatures.put('me@kaihuman.example', { markdown: 'New', new_mail: false, replies: true });
  await m.signatures.put('x@kaihuman.example', { markdown: 'X', new_mail: true, replies: true });
  const l = (await m.signatures.list()).items;
  assert.equal(l.length, 3);
  assert.equal(l[0].markdown, 'New');
  const p = { kind: 'labels' as const, add: ['A'], remove: [], tries: 5, at: 1 };
  const m2 = manage(ctx, { ...seed(), problems: [{ id: '1', ...p }, { id: '2', ...p }] });
  await m2.syncProblem.retry('1');
  await m2.syncProblem.drop('2');
  assert.deepEqual((await m2.syncProblem.list()).items, []);
  await assert.rejects(m2.syncProblem.drop('2'), (e) => code(e) === 'not_found');
});
test('stores do not share state', async () => {
  const a = mk(), b = mk();
  await a.outbox.discard('502');
  assert.equal((await b.outbox.get()).failed.length, 1);
});
