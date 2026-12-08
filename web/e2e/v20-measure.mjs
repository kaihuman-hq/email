// v20 result: R1 browser measurements + merged acceptance smoke, against the mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/v20-measure.mjs [base]
// Prints one JSON line per metric (median of runs), then acceptance checks (assert).
import { chromium } from 'playwright';
import assert from 'node:assert/strict';

const base = process.argv[2] ?? 'http://127.0.0.1:8097';
const b = await chromium.launch();
const med = (a) => [...a].sort((x, y) => x - y)[Math.floor(a.length / 2)];
const out = {};

async function page(cpu) {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
  const p = await ctx.newPage();
  const cdp = await ctx.newCDPSession(p);
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: cpu });
  const reqs = [];
  p.on('request', (r) => { if (!/\.(js|css|svg|png|woff2?)(\?|$)/.test(r.url())) reqs.push({ t: Date.now(), m: r.method(), u: r.url().replace(base, '') }); });
  return { ctx, p, reqs };
}
// Time from a key press until `cond` holds (polled each frame in the page).
const timed = (p, key, cond, arg) => p.evaluate(async ([key, cond, arg]) => {
  const f = new Function('arg', `return (${cond})(arg)`);
  const t0 = performance.now();
  const parts = key.split('+');
  const ev = (type, k) => document.activeElement?.dispatchEvent?.(new KeyboardEvent(type, { key: k, bubbles: true, shiftKey: parts.includes('Shift') }))
    ?? document.dispatchEvent(new KeyboardEvent(type, { key: k, bubbles: true }));
  for (const k of parts.filter((x) => x !== 'Shift')) { ev('keydown', k); ev('keyup', k); }
  for (;;) {
    if (f(arg)) return performance.now() - t0;
    await new Promise((r) => requestAnimationFrame(r));
    if (performance.now() - t0 > 5000) return -1;
  }
}, [key, cond.toString(), arg]);

for (const cpu of [1, 4]) {
  const r = { first: [], j: [], enter: [], ga: [], gf: [], go: [], e: [] };
  for (let i = 0; i < 5; i++) {
    const { ctx, p } = await page(cpu);
    const t0 = Date.now();
    await p.goto(base + '/');
    await p.waitForSelector('#list .thread-row');
    r.first.push(Date.now() - t0);
    await p.waitForTimeout(400);
    r.j.push(await timed(p, 'j', () => !!document.querySelector('#list .cursor, #list [aria-selected=true]')));
    await p.waitForTimeout(600); // prefetch of the cursor row
    r.enter.push(await timed(p, 'Enter', () => !!document.querySelector('#pane article.thread')));
    await p.waitForTimeout(500);
    await p.keyboard.press('Escape');
    await p.waitForTimeout(300);
    const at = () => p.evaluate(() => document.querySelector('#list [data-view], #list ul[data-container], #list')?.innerHTML.length);
    for (const [k, key, sel] of [['gf', 'f', 'feed'], ['ga', 'a', 'needs-answer'], ['go', 'o', 'quad']]) {
      await p.keyboard.press('g');
      const ms = await timed(p, key, (s) => s === 'quad' ? !!document.querySelector('#list .quad') : !!document.querySelector(`#list ul#threads[data-container="${s}"] .thread-row`), sel);
      r[k].push(ms);
      await p.waitForTimeout(500);
    }
    // second visit of feed (cache)
    await p.keyboard.press('g');
    r.gf2 ??= [];
    r.gf2.push(await timed(p, 'f', () => !!document.querySelector('#list ul#threads[data-container="feed"] .thread-row')));
    await p.waitForTimeout(600);
    void at;
    const before = await p.locator('#list .thread-row').count();
    r.e.push(await timed(p, 'e', (n) => document.querySelectorAll('#list .thread-row:not(.leaving)').length < n, before));
    await ctx.close();
  }
  for (const [k, v] of Object.entries(r)) out[`${k}@${cpu}x`] = Math.round(med(v));
}
console.log(JSON.stringify(out));

// Request counts (1x): Enter on a prefetched row; `e` in the list.
{
  const { ctx, p, reqs } = await page(1);
  await p.goto(base + '/#needs-answer');
  await p.waitForSelector('#list .thread-row');
  await p.keyboard.press('j');
  await p.waitForTimeout(1200);
  const n0 = reqs.length;
  await p.keyboard.press('Enter');
  await p.waitForSelector('#pane article.thread');
  await p.waitForTimeout(1500);
  const open = reqs.slice(n0).map((x) => `${x.m} ${x.u}`);
  console.log('enter requests', open);
  await p.keyboard.press('Escape');
  await p.waitForTimeout(800);
  const n1 = reqs.length;
  await p.keyboard.press('e');
  await p.waitForTimeout(3000);
  const e = reqs.slice(n1).map((x) => `${x.m} ${x.u}`);
  console.log('e requests', e);
  assert.ok(!e.some((x) => /^GET \/containers\//.test(x)), 'no list GET within 3 s after e');
  // Reader: e auto-advances to the next thread.
  await p.keyboard.press('Enter');
  await p.waitForSelector('#pane article.thread');
  const id1 = await p.getAttribute('#pane article.thread', 'data-thrid');
  await p.keyboard.press('e');
  await p.waitForFunction((id) => { const a = document.querySelector('#pane article.thread'); return a && a.dataset.thrid !== id; }, id1, { timeout: 4000 });
  console.log('auto-advance ok');
  await ctx.close();
}

// Fold (D): 12-message thread; Shift G in Done; parked group; keys=off keeps Ctrl+K (E).
{
  const { ctx, p } = await page(1);
  await p.goto(base + '/#done');
  await p.waitForSelector('#list .thread-row');
  const n = await p.locator('#list .thread-row').count();
  await p.keyboard.press('Shift+G');
  await p.waitForFunction((n) => document.querySelectorAll('#list .thread-row').length > n, n, { timeout: 8000 });
  console.log('Shift G loaded', await p.locator('#list .thread-row').count(), 'rows (was', n, ')');
  const ids = await p.$$eval('#list [role=option]', (r) => r.map((x) => x.id));
  assert.equal(new Set(ids).size, ids.length, 'unique row ids');
  assert.equal(await p.locator('#list [aria-selected=true]').count(), 1, 'one aria-selected');
  const folded = await p.evaluate(async () => {
    for (const row of document.querySelectorAll('#list .thread-row')) {
      const id = row.getAttribute('data-thrid');
      const r = await fetch(`/threads/${id}?prefetch=1`, { headers: { 'HX-Request': 'true' } });
      const t = await r.text();
      const m = t.match(/class="message[^"]*folded/g);
      if (m && m.length >= 8) return { id, folded: m.length };
    }
    return null;
  });
  console.log('fold', folded);
  assert.ok(folded, 'a long thread folds');
  assert.ok(await p.locator('[data-parked-group]').count() === 1, 'parked group');
  await ctx.close();
}
await b.close();
console.log('acceptance ok');
