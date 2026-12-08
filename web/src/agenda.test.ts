import test from 'node:test';
import assert from 'node:assert/strict';
import { isAgendaPath, withTzo } from './agenda.ts';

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
