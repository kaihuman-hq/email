import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import {
  checkHome, checkListPage, checkScreener, checkThreadDoc, checkSearch, checkIdentities, checkerFor,
} from './check-core.ts';

const dir = new URL('../../fixtures/', import.meta.url);

test('checkerFor: built-in checkers by file name, unknown file throws', () => {
  assert.equal(checkerFor('home.json'), checkHome);
  assert.equal(checkerFor('list-feed.json'), checkListPage);
  assert.equal(checkerFor('screener.json'), checkScreener);
  assert.equal(checkerFor('thread-1.json'), checkThreadDoc);
  assert.equal(checkerFor('search.json'), checkSearch);
  assert.equal(checkerFor('identities.json'), checkIdentities);
  assert.throws(() => checkerFor('nothing-known.json'), /no checker/);
});

const files = readdirSync(dir).filter((f) => f.endsWith('.json'));

test('fixtures exist', () => {
  assert.ok(files.length >= 9, `found ${files.length}`);
});

for (const f of files) {
  test(`fixture ${f}`, () => {
    const v = JSON.parse(readFileSync(new URL(f, dir), 'utf8'));
    assert.deepEqual(checkerFor(f)(v), []);
  });
}

test('thread ids in lists and docs line up', () => {
  const rd = (f: string) => JSON.parse(readFileSync(new URL(f, dir), 'utf8'));
  const ids = (l: any) => l.items.flatMap((i: any) => (i.t === 'stack' ? [i.newest.id] : [i.id]));
  assert.ok(ids(rd('list-needs-answer.json')).includes(rd('thread-1.json').thread.id));
  assert.ok(ids(rd('list-feed.json')).includes(rd('thread-html.json').thread.id));
});

const okThread = () =>
  JSON.parse(readFileSync(new URL('list-feed.json', dir), 'utf8')).items[0];

test('bad ring is reported', () => {
  const t = okThread();
  t.from.tile.ring = 'huge';
  const p = checkListPage({ items: [t], next: null, asof: '1', total: 1 });
  assert.ok(p.some((x) => x.includes('items[0].from.tile.ring')), p.join('\n'));
});

test('number id is reported', () => {
  const t = okThread();
  t.id = 1001;
  const p = checkListPage({ items: [t], next: null, asof: '1', total: 1 });
  assert.ok(p.some((x) => x.includes('items[0].id')), p.join('\n'));
});

test('float time is reported', () => {
  const t = okThread();
  t.at = 1.5;
  assert.ok(checkListPage({ items: [t], next: null, asof: '1', total: 1 }).length > 0);
});

test('non-object is reported', () => {
  assert.deepEqual(checkHome(null), ['home: expected object']);
});

test('row dev / invite / category / warn: valid shapes pass, bad ones are reported', () => {
  const t = okThread();
  t.dev = { source: 'github', repo: 'a/b', kind: 'pr', status: 'merged', ref: '#1', title: 'T', status_label: 'Merged' };
  t.invite = { kind: 'invite', when: 'Thu 10 Dec 14:00', answer: 'yes' };
  t.category = 'dev';
  t.warn = 'Links go elsewhere';
  assert.deepEqual(checkListPage({ items: [t], next: null, asof: '1', total: 1 }), []);
  t.dev = { source: 'gitlab', kind: 'pr', status: 'merged', title: 1 };
  t.invite = { kind: 'party', answer: 'sure' };
  const p = checkListPage({ items: [t], next: null, asof: '1', total: 1 });
  for (const k of ['items[0].dev.source', 'items[0].dev.title', 'items[0].invite.kind', 'items[0].invite.answer']) {
    assert.ok(p.some((x) => x.includes(k)), `${k}: ${p.join('\n')}`);
  }
});

test('sent rows: `to` must be a non-empty Who array when present', () => {
  const t = okThread();
  t.to = [{ name: 'Bob', addr: 'bob@x.example', mine: false }];
  assert.deepEqual(checkListPage({ items: [t], next: null, asof: '0', total: 1 }), []);
  t.to = [];
  assert.ok(checkListPage({ items: [t], next: null, asof: '0', total: 1 }).some((x) => x.includes('items[0].to')));
  t.to = [{ name: 'Bob' }];
  assert.ok(checkListPage({ items: [t], next: null, asof: '0', total: 1 }).some((x) => x.includes('items[0].to[0].addr')));
});
