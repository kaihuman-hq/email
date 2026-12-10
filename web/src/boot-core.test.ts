import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

(globalThis as { location?: unknown }).location = { origin: 'http://x' };
const { startUrl, listFromHash, sameList, bootText, NAMED } = await import('./boot-core.ts');
const filters = await import('./filters.ts');

const store = (o: Record<string, string>) => ({ get: (k: string) => o[k] ?? null });
const none = store({});

// `__bootUrl` from the shipped theme-init.js, run without its side effects.
const src = readFileSync(new URL('../public/theme-init.js', import.meta.url), 'utf8');
const fnSrc = /function __bootUrl[\s\S]*?\n}\n/.exec(src)?.[0];
assert.ok(fnSrc, 'theme-init.js defines __bootUrl');
const ctx = vm.createContext({ URL, JSON, encodeURIComponent });
vm.runInContext(`${fnSrc}; this.f = __bootUrl;`, ctx);
const jsBoot = (ctx as { f: (h: string, l: unknown, s: unknown, w: number) => string | null }).f;
const ls = (o: Record<string, string>) => ({ getItem: (k: string) => o[k] ?? null });

test('start url from the hash', () => {
  assert.equal(startUrl('#feed', none, none, 1280), '/containers/feed');
  assert.equal(startUrl('#feed?f=unread', none, none, 1280), '/containers/feed?f=unread');
  assert.equal(startUrl('#label?label=Work', none, none, 1280), '/view/label?label=Work');
  assert.equal(startUrl('#zen-feed', none, none, 1280), '/containers/feed');
  assert.equal(startUrl('#search?q=x', none, none, 1280), '/search?q=x');
  assert.equal(startUrl('#projects?p=Acme%20x', none, none, 1280), '/projects?p=Acme%20x');
  assert.equal(startUrl('#nope', none, none, 1280), null);
  assert.equal(startUrl('#label', none, none, 1280), null);
});

test('start url from pref:start, overview-first, default', () => {
  assert.equal(startUrl('', none, none, 1280), '/containers/needs-answer');
  assert.equal(startUrl('', store({ 'pref:start': 'screener' }), none, 1280), '/containers/screener');
  assert.equal(startUrl('', store({ 'pref:start': 'needs-answer', 'overview-first': '1' }), none, 1700), '/overview');
  assert.equal(startUrl('', store({ 'overview-first': '1' }), none, 1280), '/containers/needs-answer');
  assert.equal(startUrl('#feed', store({ 'pref:start': 'screener' }), none, 1280), '/containers/feed');
  assert.equal(startUrl('', store({ 'pref:start': 'today' }), none, 1280), '/today');
  assert.equal(startUrl('#today', none, none, 1280), '/today');
});

test('remembered filters of this tab ride along, never on search or an explicit f', () => {
  const mem = store({ 'list-filters': JSON.stringify({ '/containers/feed': 'unread,attach', '/search': 'x', '/view/label?label=Work': 'unread' }) });
  assert.equal(startUrl('#feed', none, mem, 1280), '/containers/feed?f=unread%2Cattach');
  assert.equal(startUrl('#feed?f=read', none, mem, 1280), '/containers/feed?f=read');
  assert.equal(startUrl('#search?q=a', none, mem, 1280), '/search?q=a');
  assert.equal(startUrl('#label?label=Work', none, mem, 1280), '/view/label?label=Work&f=unread');
  assert.equal(startUrl('#feed', none, store({ 'list-filters': '{bad' }), 1280), '/containers/feed');
});

test('hash table matches filters.ts', () => {
  for (const [name, path] of Object.entries(NAMED)) {
    const q = name === 'label' ? '?label=a' : '';
    assert.equal(listFromHash(`#${name}${q}`), filters.fromHash(`#${name}${q}`), name);
    assert.equal(filters.toHash(path + q), `#${name}${q}`, name);
  }
  for (const c of ['screener', 'needs-answer', 'waiting', 'feed', 'paper-trail', 'done']) {
    assert.equal(listFromHash(`#${c}`), filters.fromHash(`#${c}`));
  }
});

test('theme-init.js computes the same start url', () => {
  const cases: [string, Record<string, string>, Record<string, string>, number][] = [
    ['', {}, {}, 1280], ['#feed', {}, {}, 1280], ['#feed?f=unread', {}, {}, 1280], ['#zen-done', {}, {}, 1280],
    ['#label?label=Work', {}, { 'list-filters': '{"/view/label?label=Work":"unread"}' }, 1280],
    ['', { 'pref:start': 'overview' }, {}, 1280], ['', { 'overview-first': '1' }, {}, 1700], ['#bogus', {}, {}, 1280],
    ['#feed', {}, { 'list-filters': '{"/containers/feed":"unread,attach"}' }, 1280], ['#search?q=x', {}, {}, 1280],
    ['', {}, { 'list-filters': 'nope' }, 1280],
  ];
  for (const name of Object.keys(NAMED)) cases.push([`#${name}${name === 'label' ? '?label=x' : ''}`, {}, {}, 1280]);
  for (const [h, l, s, w] of cases) assert.equal(jsBoot(h, ls(l), ls(s), w), startUrl(h, store(l), store(s), w), h || JSON.stringify(l));
});

test('sameList ignores f, compares path and other params', () => {
  const b = (url: string) => ({ url, list: Promise.resolve(''), sidebar: Promise.resolve('') });
  assert.equal(sameList(b('/containers/feed?f=unread'), '/containers/feed'), true);
  assert.equal(sameList(b('/containers/feed'), '/containers/done'), false);
  assert.equal(sameList(b('/view/label?label=A'), '/view/label?label=B'), false);
  assert.equal(sameList(undefined, '/containers/feed'), false);
});

// theme-init.js reads the body itself: text for a 200, null for another status, a redirect or no answer.
const fnText = /var text = function[\s\S]*?\n    };\n/.exec(src)?.[0];
const tctx = vm.createContext({});
vm.runInContext(`${fnText}; this.text = text;`, tctx);
const jsText = (tctx as { text: (p: Promise<unknown>) => Promise<string | null> }).text;

test('boot text: 200 gives the body; a failure, redirect or another status falls back (null)', async () => {
  assert.equal(await bootText(jsText(Promise.resolve(new Response('<ul></ul>')))), '<ul></ul>');
  assert.equal(await bootText(jsText(Promise.resolve(new Response('x', { status: 401 })))), null);
  assert.equal(await bootText(jsText(Promise.resolve(new Response('x', { status: 502 })))), null);
  const redirected = new Response('login');
  Object.defineProperty(redirected, 'redirected', { value: true });
  assert.equal(await bootText(jsText(Promise.resolve(redirected))), null);
  assert.equal(await bootText(jsText(Promise.reject(new TypeError('offline')))), null);
  assert.equal(await bootText(Promise.reject(new Error('x'))), null);
  assert.equal(await bootText(undefined), null);
});
