import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createStore, type FixtureData } from './fixture-core.ts';
import type { ListPage, Home, ThreadDoc, Sender, SearchOut, Identity, View } from './types.ts';
import { checkSweep, checkSuggestions } from './check-zero-core.ts';

const j = (f: string) => JSON.parse(readFileSync(new URL(`../../fixtures/${f}.json`, import.meta.url), 'utf8'));
function data(): FixtureData {
  return {
    home: j('home') as Home,
    lists: { 'needs-answer': j('list-needs-answer'), feed: j('list-feed'), done: j('list-done') } as Partial<Record<View, ListPage>>,
    threads: [j('thread-1') as ThreadDoc],
    screener: j('screener') as { senders: Sender[] },
    search: j('search') as SearchOut,
    identities: j('identities') as { identities: Identity[] },
  };
}
const mk = () => createStore(data(), { now: () => 1797060000 }).api;

test('demo sweep passes the shape checker and adds up', async () => {
  const s = await mk().sweep(0);
  assert.deepEqual(checkSweep(s), []);
  assert.equal(s.batches.length, 7);
  assert.equal(s.total, s.batches.reduce((n, b) => n + b.count, 0));
  assert.equal(s.est_seconds, 7 * 15);
  assert.deepEqual(checkSuggestions(await mk().suggestions()), []);
});

test('sweep op acts on ids ∩ batch, moves counts, saves the rule; undo restores', async () => {
  const api = mk();
  const h0 = await api.home(0);
  const out = await api.actions([{ op: 'sweep', batch: 'notice:from:noreply@stripe.example', ids: ['9910', '9911', '1'], action: 'move', to: 'feed', rule: true }]);
  const r = out.results[0];
  assert.equal(r.ok, true);
  assert.deepEqual(r.done, ['9910', '9911']);
  assert.ok(r.rule_id);
  assert.equal(out.counts['needs-answer'].total, h0.counts['needs-answer'].total - 2);
  assert.equal(out.counts.feed.total, h0.counts.feed.total + 2);
  assert.equal(out.open, h0.open - 2);
  assert.equal((await api.sweep(0)).batches.some((b) => b.id.includes('stripe')), false);
  const back = await api.actions(r.undo!);
  assert.equal(back.results[0].ok, true);
  assert.equal(back.counts['needs-answer'].total, h0.counts['needs-answer'].total);
  assert.equal(back.counts.feed.total, h0.counts.feed.total);
  assert.equal((await api.sweep(0)).batches.length, 7);
  // the undo's own undo redoes it
  assert.equal((await api.actions(back.results[0].undo!)).results[0].ok, true);
  assert.equal((await api.sweep(0)).batches.length, 6);
});

test('keep hides the batch, moves nothing; unknown batch fails', async () => {
  const api = mk();
  const h0 = await api.home(0);
  const out = await api.actions([{ op: 'sweep', batch: 'todo:stale', ids: ['9930', '9931'], action: 'keep' }]);
  assert.equal(out.results[0].ok, true);
  assert.deepEqual(out.counts, h0.counts);
  assert.equal((await api.sweep(0)).batches.length, 6);
  const bad = await api.actions([{ op: 'sweep', batch: 'nope', ids: ['1'], action: 'done' }]);
  assert.equal(bad.results[0].ok, false);
});

test('first Done of a machine sender offers a rule once; people never', async () => {
  const api = mk();
  const feed = (await api.list('feed')).items.filter((i) => i.t === 'thread');
  const a = await api.actions([{ op: 'done', ids: [feed[0].t === 'thread' ? feed[0].id : ''] }]);
  assert.match(a.results[0].suggest!.text, /Skip the inbox/);
  assert.deepEqual(a.results[0].suggest!.actions, [{ id: 'archive' }]);
  const human = await api.actions([{ op: 'done', ids: ['1003'] }]);
  assert.equal(human.results[0].suggest, undefined);
  // undo + redo of the same sender: offered once only
  await api.actions(a.results[0].undo!);
  const again = await api.actions([{ op: 'done', ids: [feed[0].t === 'thread' ? feed[0].id : ''] }]);
  assert.equal(again.results[0].suggest, undefined);
});

test('accept and dismiss drop the suggestion', async () => {
  const api = mk();
  const { items } = await api.suggestions();
  const acc = await api.suggestionAccept({ key: items[0].key, action: 'delete', apply: true });
  assert.ok(acc.rule_id);
  const d = await api.suggestionDismiss(items[1].key);
  assert.ok(d.until > 1797060000);
  assert.equal((await api.suggestions()).items.length, 0);
});
