import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import {
  checkHome, checkListPage, checkScreener, checkThreadDoc, checkSearch, checkIdentities,
} from './check-core.ts';

const dir = new URL('../../fixtures/', import.meta.url);

function checkerFor(name: string): (v: unknown) => string[] {
  if (name === 'home.json') return checkHome;
  if (name.startsWith('list-')) return checkListPage;
  if (name === 'screener.json') return checkScreener;
  if (name.startsWith('thread-')) return checkThreadDoc;
  if (name === 'search.json') return checkSearch;
  if (name === 'identities.json') return checkIdentities;
  throw new Error(`no checker for fixture ${name}`);
}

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
