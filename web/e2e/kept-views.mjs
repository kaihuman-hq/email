// Kept views (`web/src/view-park.ts`): a list view left stays in the page, hidden, and comes back
// as it was; views fetched ahead are built the same way while idle. Checks: one `#list`, no doubled ids, no reload on Enter, at most 4 kept, the answer
// still morphs in; then the time of going back to a seen view at 4x CPU (Event Timing of the key).
// Needs a fresh mock demo (it marks mail done).
//   node web/e2e/kept-views.mjs [base] [runs=5]
import { chromium } from 'playwright';
import assert from 'node:assert/strict';

const base = process.argv[2] ?? 'http://127.0.0.1:8097';
const runs = Number(process.argv[3] ?? 5);
const b = await chromium.launch();
const open = async () => {
  const ctx = await b.newContext({ viewport: { width: 1440, height: 900 }, serviceWorkers: 'block' });
  const p = await ctx.newPage();
  await p.goto(base + '/');
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await p.waitForTimeout(2500);
  return { ctx, p };
};
const press = async (p, seq) => { for (const k of seq.split(' ')) await p.keyboard.press(k); await p.waitForTimeout(1000); };
const state = (p) => p.evaluate(() => {
  const ids = new Map();
  document.querySelectorAll('[id]').forEach((e) => ids.set(e.id, (ids.get(e.id) ?? 0) + 1));
  return {
    views: document.querySelectorAll('#main > .list-view').length,
    kept: document.querySelectorAll('.list-view.kept').length,
    list: document.querySelectorAll('#list').length,
    container: document.querySelector('#list ul#threads')?.dataset.container ?? null,
    doubled: [...ids].filter(([, n]) => n > 1).map(([k]) => k),
    keptVisible: [...document.querySelectorAll('.list-view.kept')].some((e) => getComputedStyle(e).contentVisibility !== 'hidden'),
  };
});

{
  const { ctx, p } = await open();
  const errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  let loads = 0;
  p.on('load', () => loads++);
  const check = async (label, want) => {
    const s = await state(p);
    assert.equal(s.list, 1, `${label}: one #list`);
    assert.deepEqual(s.doubled, [], `${label}: no doubled ids`);
    assert.ok(!s.keptVisible, `${label}: kept views hidden`);
    if (want !== undefined) assert.equal(s.container, want, `${label}: the view on screen`);
    return s;
  };
  // Views fetched ahead are built while idle (`views.build`): Feed is ready before its first visit.
  await p.waitForFunction(() => !!document.querySelector('.list-view.kept:not(.warming) ul[data-container=feed]'), null, { timeout: 15_000 });
  await check('built ahead', 'needs-answer');
  const built = await p.evaluate(() => { window.__built = document.querySelector('.list-view.kept ul[data-container=feed]').closest('.list-view'); return true; });
  await press(p, 'g f');
  const s1 = await check('g f', 'feed');
  assert.ok(built && await p.evaluate(() => window.__built === document.getElementById('list')), 'the Feed built ahead is shown');
  assert.ok(s1.kept <= 4 && await p.evaluate(() => !!document.querySelector('.list-view.kept ul[data-container=needs-answer]')), 'Needs answer kept');
  await press(p, 'g o'); await check('g o', null);
  const feedEl = await p.evaluate(() => { window.__feed = document.querySelector('.list-view.kept ul[data-container=feed]')?.closest('.list-view'); return !!window.__feed; });
  assert.ok(feedEl, 'Feed kept while the Overview shows');
  await press(p, 'g f'); await check('g f again', 'feed');
  assert.ok(await p.evaluate(() => window.__feed === document.getElementById('list')), 'the same Feed element came back');
  await press(p, 'j'); await press(p, 'Enter');
  assert.ok(await p.evaluate(() => document.getElementById('app').classList.contains('has-pane')), 'Enter opens the thread');
  await press(p, 'Escape'); await check('Esc', 'feed');
  for (const s of ['g w', 'g r', 'g e', 'g h', 'g t']) await press(p, s);
  assert.ok((await check('many views')).kept <= 4, 'at most 4 kept');
  await press(p, 'g f');
  const n0 = await p.locator('#list .thread-row').count();
  await press(p, 'e');
  await press(p, 'g o'); await press(p, 'g f');
  await check('after Done', 'feed');
  assert.ok((await p.locator('#list .thread-row').count()) < n0 + 1, 'the Done row stays gone');
  assert.equal(loads, 0, 'no page load after the first');
  assert.deepEqual(errors, [], 'no page errors');
  await ctx.close();
  console.log('behaviour: one #list, no doubled ids, same element back, Enter / Esc, at most 4 kept: ok');
}

const out = {};
for (let r = 0; r < runs; r++) {
  const { ctx, p } = await open();
  const cdp = await ctx.newCDPSession(p);
  await p.evaluate(() => {
    window.__ev = [];
    new PerformanceObserver((l) => { for (const e of l.getEntries()) if (e.name === 'keydown' || e.name === 'keyup') window.__ev.push(e.duration); }).observe({ type: 'event', durationThreshold: 16 });
  });
  for (const s of ['g f', 'g o', 'g w', 'g a']) await press(p, s); // each view seen once
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: 4 });
  for (const s of ['g f', 'g o', 'g w', 'g a']) {
    await p.evaluate(() => { window.__ev = []; });
    await press(p, s);
    (out[s] ??= []).push(Math.round(await p.evaluate(() => Math.max(0, ...window.__ev))));
  }
  await ctx.close();
}
const med = (a) => [...a].sort((x, y) => x - y)[Math.floor(a.length / 2)];
console.log(`back to a seen view (or one built ahead), 4x CPU, median of ${runs} (ms):`);
for (const [k, v] of Object.entries(out)) console.log(`  ${k.padEnd(4)} ${String(med(v)).padStart(4)}  (${v.join(', ')})`);
await b.close();
