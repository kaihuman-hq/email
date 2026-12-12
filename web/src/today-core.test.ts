import { test } from 'node:test';
import assert from 'node:assert/strict';
import { isTodayPath, stripTzo, stepSection, withTzo } from './today-core.ts';

test('section focus order wraps and skips absent sections', () => {
  const present = ['stale', 'needs', 'due'];
  assert.equal(stepSection(present, 'needs', 1), 'due');
  assert.equal(stepSection(present, 'due', 1), 'stale');
  assert.equal(stepSection(present, 'stale', 1), 'needs');
  assert.equal(stepSection(present, 'needs', -1), 'stale');
  assert.equal(stepSection(present, '', 1), 'needs');
  assert.equal(stepSection(present, 'agenda', -1), 'stale');
  assert.equal(stepSection([], 'needs', 1), null);
});

test('only /today gets the browser offset', () => {
  assert.ok(isTodayPath('/today') && isTodayPath('/today?tzo=1'));
  assert.ok(!isTodayPath('/todayx') && !isTodayPath('/agenda'));
  const p: Record<string, string> = {};
  withTzo(p, -60);
  assert.equal(p.tzo, '-60');
});

test('stripTzo removes every tzo so htmx adds exactly one', () => {
  assert.equal(stripTzo('/today?tzo=-60'), '/today');
  assert.equal(stripTzo('/today?tzo=-60&tzo=-60&tzo=-60'), '/today');
  assert.equal(stripTzo('/today?a=1&tzo=-60&b=2'), '/today?a=1&b=2');
  assert.equal(stripTzo('/today'), '/today');
});

test('Home also carries the time zone', () => {
  assert.equal(isTodayPath('/home'), true);
  assert.equal(isTodayPath('/home?x=1'), true);
  assert.equal(isTodayPath('/homes'), false);
});
