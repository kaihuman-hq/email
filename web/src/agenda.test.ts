import test from 'node:test';
import assert from 'node:assert/strict';
import { isAgendaPath, stripTzo, withTzo } from './agenda.ts';

test('only the agenda request gets tzo', () => {
  assert.equal(isAgendaPath('/agenda'), true);
  assert.equal(isAgendaPath('/agenda?x=1'), true);
  assert.equal(isAgendaPath('/agendas'), false);
  assert.equal(isAgendaPath('/containers/feed'), false);
});

test('tzo is the browser offset in minutes (UTC - local)', () => {
  const p: Record<string, string> = {};
  withTzo(p, -720);
  assert.equal(p.tzo, '-720');
  withTzo(p, 0);
  assert.equal(p.tzo, '0');
});

test('stripTzo leaves no tzo for htmx to duplicate', () => {
  assert.equal(stripTzo('/agenda?tzo=-60&tzo=-60'), '/agenda');
  assert.equal(stripTzo('/agenda?x=1&tzo=0'), '/agenda?x=1');
});
