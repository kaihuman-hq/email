import { test } from 'node:test';
import assert from 'node:assert/strict';
import { bulkBody, checkState, deleteText, nameError, parseHash, projectHash, rankProjects, stepProject, threadBody, toastText, toggleOp } from './project-core.ts';

test('picker order: exact, prefix, substring, create last', () => {
  const r = rankProjects(['Beta Acme', 'Acme', 'Acme Corp', 'Zed'], 'acme');
  assert.deepEqual(r.map((x) => x.name), ['Acme', 'Acme Corp', 'Beta Acme']);
  assert.ok(r.every((x) => !x.create));
  assert.deepEqual(rankProjects(['Beta Acme', 'Acme Corp'], 'acme').map((x) => x.name), ['Acme Corp', 'Beta Acme', 'acme']);
});
test('no create row on an exact match, create first when nothing matches', () => {
  assert.equal(rankProjects(['Acme'], 'acme').some((x) => x.create), false);
  assert.deepEqual(rankProjects(['Acme'], 'Zed'), [{ name: 'Zed', create: true }]);
  assert.deepEqual(rankProjects(['B', 'A'], ''), [{ name: 'B', create: false }, { name: 'A', create: false }]);
});
test('check state and toggle', () => {
  const s = [['A', 'B'], ['A'], []];
  assert.equal(checkState('A', s), 'some');
  assert.equal(checkState('B', s), 'some');
  assert.equal(checkState('C', s), 'none');
  assert.equal(checkState('A', [['A'], ['A']]), 'all');
  assert.equal(checkState('A', []), 'none');
  assert.equal(toggleOp('all'), 'remove');
  assert.equal(toggleOp('some'), 'add');
  assert.equal(toggleOp('none'), 'add');
});
test('name rules mirror the server', () => {
  assert.equal(nameError('Acme', ['Beta']), '');
  assert.notEqual(nameError('  ', []), '');
  assert.notEqual(nameError('a/b', []), '');
  assert.notEqual(nameError('\\x', []), '');
  assert.notEqual(nameError('..', []), '');
  assert.notEqual(nameError('x'.repeat(61), []), '');
  assert.equal(nameError('x'.repeat(60), []), '');
  assert.notEqual(nameError('acme', ['Acme']), '');
});
test('hash parse and build', () => {
  assert.equal(parseHash('#projects?p=Acme'), 'Acme');
  assert.equal(parseHash('#projects?p=Acme%20Corp'), 'Acme Corp');
  assert.equal(parseHash('#projects'), null);
  assert.equal(parseHash('#label?p=x'), null);
  assert.equal(projectHash('A B'), '#projects?p=A%20B');
  assert.equal(parseHash(projectHash('Ä&b')), 'Ä&b');
  assert.equal(projectHash(), '#projects');
});
test('step wraps', () => {
  const n = ['A', 'B', 'C'];
  assert.equal(stepProject(n, 'A', 1), 'B');
  assert.equal(stepProject(n, 'C', 1), 'A');
  assert.equal(stepProject(n, 'A', -1), 'C');
  assert.equal(stepProject(n, '?', 1), 'A');
  assert.equal(stepProject([], 'A', 1), null);
});
test('texts and bodies', () => {
  assert.equal(deleteText('Acme', 12), 'Delete project Acme? The Gmail label Projects/Acme is removed from 12 conversations. Mail stays.');
  assert.match(deleteText('Acme', 1), /1 conversation\./);
  assert.equal(toastText('add', 'Acme', 1), 'Added conversation to “Acme”');
  assert.equal(toastText('remove', 'Acme', 3), 'Removed 3 conversations from “Acme”');
  assert.equal(bulkBody({ ids: ['1', '2'] }, 'Acme', 'add', false).toString(), 'project=Acme&op=add&ids=1&ids=2');
  assert.equal(bulkBody({ ids: [], group: 'npm:@x' }, 'A', 'add', true).get('group'), 'npm:@x');
  assert.equal(bulkBody({ ids: ['1'], group: 'g' }, 'A', 'add', true).getAll('ids').length, 0);
  assert.equal(bulkBody({ ids: ['1'] }, 'A', 'add', true).get('create'), '1');
  assert.equal(threadBody('A', 'remove', false).has('create'), false);
});
