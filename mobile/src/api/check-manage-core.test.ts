import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { manageChecker } from './check-manage-core.ts';

const rd = (f: string) => JSON.parse(readFileSync(new URL(`../../fixtures/${f}`, import.meta.url), 'utf8'));

test('unknown file: null', () => assert.equal(manageChecker('home.json'), null));
test('every manage fixture passes', () => {
  for (const f of ['activity', 'projects', 'project-contacts', 'rules', 'sender-rules', 'outbox', 'agenda', 'signatures']) {
    assert.deepEqual(manageChecker(`${f}.json`)!(rd(`${f}.json`)), [], f);
  }
});
test('heat level out of range and length mismatch', () => {
  const a = rd('activity.json');
  a.heat.levels[0] = 7;
  a.heat.levels.pop();
  const p = manageChecker('activity.json')!(a);
  assert.ok(p.some((x) => x.includes('heat.levels[0]')), p.join('\n'));
  assert.ok(p.some((x) => x.includes('differ in length')));
});
test('rule with unknown op and number id', () => {
  const r = rd('rules.json');
  r.smart[0].conditions.conditions[0].op = 'like';
  r.smart[1].id = 2;
  const p = manageChecker('rules.json')!(r);
  assert.ok(p.some((x) => x.includes('smart[0].conditions.conditions[0].op')));
  assert.ok(p.some((x) => x.includes('smart[1].id')));
});
test('move action needs a container; outbox failed needs error', () => {
  const r = rd('rules.json');
  r.smart[0].actions[1].container = 'inbox';
  assert.ok(manageChecker('rules.json')!(r).some((x) => x.includes('container')));
  const o = rd('outbox.json');
  delete o.failed[0].error;
  assert.ok(manageChecker('outbox.json')!(o).some((x) => x.includes('failed[0].error')));
});
