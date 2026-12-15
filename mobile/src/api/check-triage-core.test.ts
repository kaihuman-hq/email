import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { checkConfig, checkThreadDoc2, triageChecker } from './check-triage-core.ts';

const j = (f: string) => JSON.parse(readFileSync(new URL(`../../fixtures/${f}`, import.meta.url), 'utf8'));

test('triage fixtures pass their checkers', () => {
  assert.deepEqual(triageChecker('config.json')!(j('config.json')), []);
  assert.deepEqual(triageChecker('thread-invite.json')!(j('thread-invite.json')), []);
  assert.equal(triageChecker('home.json'), null);
});

test('bad shapes are reported', () => {
  const c = j('config.json');
  c.notify_scope = 'loud'; c.labels[0].hue = 'red';
  const p = checkConfig(c);
  assert.ok(p.some((x) => x.includes('notify_scope')) && p.some((x) => x.includes('labels[0]')), p.join('\n'));
  const d = j('thread-invite.json');
  delete d.unsub; d.invite.answer = 'sure'; d.thread.state.delete_on = 'soon'; d.thread.projects = [];
  const q = checkThreadDoc2(d);
  for (const k of ['unsub', 'invite.answer', 'delete_on', 'projects']) assert.ok(q.some((x) => x.includes(k)), `${k}: ${q.join('\n')}`);
});
