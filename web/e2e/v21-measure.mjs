// v21 WP-D: the v20 measurements + smoke (fold assert fixed: thread 6000 is opened by id), plus first
// load (cold, boot fetch, chunks), row size and hover actions. Against the mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/v21-measure.mjs [base]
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
  const r = { first: [], j: [], enter: [], ga: [], gf: [], go: [], gh: [], ga2: [], e: [] };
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
    for (const [k, key, sel] of [['gf', 'f', 'feed'], ['ga', 'a', 'needs-answer'], ['go', 'o', 'quad'], ['gh', 'h', 'today'], ['ga2', 'a', 'needs-answer']]) {
      await p.keyboard.press('g');
      const ms = await timed(p, key, (s) => s === 'quad' ? !!document.querySelector('#list .quad') : s === 'today' ? !!document.querySelector('#list .today-head') : !!document.querySelector(`#list ul#threads[data-container="${s}"] .thread-row`), sel);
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
  await p.keyboard.press('Escape');
  await p.evaluate(() => window.htmx.ajax('get', '/threads/6000', '#pane'));
  await p.waitForSelector('#pane article.thread[data-thrid="6000"]');
  const folded = await p.locator('#pane li.message.folded').count();
  console.log('fold', folded);
  // 10 while two messages are unread, 11 once read (an earlier run of this script opened it).
  assert.ok(folded === 10 || folded === 11, 'the 12-message demo thread folds all read but the last');
  assert.ok(await p.locator('[data-parked-group]').count() === 1, 'parked group');
  await ctx.close();
}

// v21 first load, cold (new context = empty cache), 4x CPU: first row painted; the list request
// (boot fetch in theme-init.js) starts before app.js has arrived; no calendar chunk.
for (const net of [false, true]) {
  const first = [], inPage = [];
  let order = null, chunks = null;
  for (let i = 0; i < 5; i++) {
    const { ctx, p } = await page(4);
    // A real link (Fly behind Cloudflare): without latency every request is done before app.js runs.
    if (net) await (await ctx.newCDPSession(p)).send('Network.emulateNetworkConditions', { offline: false, latency: 40, downloadThroughput: 2.5e6, uploadThroughput: 1e6 });
    const t = {};
    const seen = [];
    p.on('requestfinished', (r) => {
      const u = r.url().replace(base, '');
      seen.push(u);
      const tm = r.timing();
      if (/^\/assets\/app\.js/.test(u)) t.appEnd = tm.startTime + tm.responseEnd;
      if (/^\/containers\/needs-answer/.test(u) && t.listStart === undefined) t.listStart = tm.startTime;
    });
    await p.addInitScript(() => {
      new MutationObserver((_, o) => {
        if (document.querySelector('#list .thread-row')) { o.disconnect(); requestAnimationFrame(() => { window.__firstRow = performance.now(); }); }
      }).observe(document, { childList: true, subtree: true });
    });
    const t0 = Date.now();
    await p.goto(base + '/');
    await p.waitForSelector('#list .thread-row');
    first.push(Date.now() - t0);
    inPage.push(await p.waitForFunction(() => window.__firstRow).then((h) => h.jsonValue()));
    await p.waitForTimeout(800);
    order = t;
    chunks = seen.filter((u) => u.startsWith('/assets/c/'));
    await ctx.close();
  }
  const k = net ? 'cold-first-net' : 'cold-first';
  out[`${k}@4x`] = Math.round(med(first));
  out[`${k}-inpage@4x`] = Math.round(med(inPage));
  console.log(JSON.stringify({ [`${k}@4x`]: out[`${k}@4x`], [`${k}-inpage@4x`]: out[`${k}-inpage@4x`], listStartBeforeAppEnd: order.listStart < order.appEnd, chunks }));
  if (net) assert.ok(order.listStart < order.appEnd, 'list request starts before app.js ends (40 ms link)');
  assert.ok(!chunks.some((u) => /calendar/.test(u)), 'first load fetches no calendar chunk');
}

// Entry size, list row size.
{
  const { ctx, p } = await page(1);
  await p.goto(base + '/');
  await p.waitForSelector('#list .thread-row');
  const sizes = await p.evaluate(async () => {
    const app = (await (await fetch('/assets/app.js')).arrayBuffer()).byteLength;
    const html = await (await fetch('/containers/done', { headers: { 'HX-Request': 'true' } })).text();
    const rows = (html.match(/class="thread-row/g) ?? []).length;
    return { app, rows, perRow: Math.round(html.length / rows) };
  });
  console.log(JSON.stringify(sizes));
  // v22 (inline reply, server drafts, view prefetch) adds ~4 KB: budget 280 KB, was 270.
  // Fix round (key remap + keymap.json, draft rev conflict / uploads, keyset tails) ~10 KB: 300 KB.
  // fix2: palette, compose parts and the send toast are chunks (243 KB): budget 250 KB.
  // Agent API merge onto main (main at 249,999 B): budget 255 KB.
  assert.ok(sizes.app < 255_000, `app.js ${sizes.app} B under 255 KB`);
  assert.ok(sizes.perRow < 1500, `list HTML ${sizes.perRow} B per row under 1.5 KB`);
  // `g k` loads the calendar chunk once and the calendar mounts.
  const cal = [];
  p.on('request', (r) => { if (/\/assets\/c\/calendar/.test(r.url())) cal.push(r.url()); });
  await p.keyboard.press('g');
  await p.keyboard.press('k');
  await p.waitForSelector('#calendar[data-mounted]', { timeout: 8000 });
  await p.keyboard.press('g');
  await p.keyboard.press('a');
  await p.waitForSelector('#list ul#threads[data-container="needs-answer"] .thread-row');
  await p.keyboard.press('g');
  await p.keyboard.press('k');
  await p.waitForSelector('#calendar[data-mounted]', { timeout: 8000 });
  console.log('calendar chunk requests', cal.length);
  assert.equal(cal.filter((u) => u.endsWith('.js')).length, 1, 'calendar JS chunk loaded once');
  await ctx.close();
}

// Hover actions: injected on hover, none in the markup; 3 clicks at one spot delete 3 rows; invite overlay.
{
  const { ctx, p } = await page(1);
  await p.goto(base + '/#needs-answer');
  await p.waitForSelector('#list .thread-row');
  assert.equal(await p.locator('#list .thread-row:not(:has(.chip-invite)) > .row-actions').count(), 0, 'no server row actions');
  const row = p.locator('#threads > li:not(.stack) > .thread-row:not(:has(.row-actions))').first();
  await row.hover();
  await p.waitForSelector('#list .thread-row:hover > .row-actions [data-act=trash]');
  const btn = await p.locator('#list .thread-row:hover > .row-actions [data-act=trash]').boundingBox();
  // Top-level items: a click that lands on a stack head deletes the stack (one item).
  const items = () => p.locator('#threads > li:not(.leaving)').count();
  const n0 = await items();
  for (let i = 0; i < 3; i++) {
    await p.mouse.click(btn.x + btn.width / 2, btn.y + btn.height / 2);
    await p.waitForTimeout(450);
  }
  const n1 = await items();
  console.log('rehover: rows', n0, '->', n1);
  assert.equal(n0 - n1, 3, '3 clicks at one spot delete 3 rows (items)');
  await p.goto(base + '/#done');
  // The Done list, not the old one: a view left behind stays in the page (`view-park.ts`).
  await p.waitForSelector('#list ul#threads[data-container="done"] .thread-row');
  const r2 = p.locator('#threads > li:not(.stack) > .thread-row:not(:has(.chip-invite))').first();
  await r2.hover();
  assert.ok(await p.locator('#list .thread-row:hover [data-act=done]').isDisabled(), 'Done disabled in Done');
  const inv = await p.evaluate(async () => {
    const h = await (await fetch('/containers/needs-answer', { headers: { 'HX-Request': 'true' } })).text();
    return (h.match(/class="row-actions" data-set="(cal|mail)"/g) ?? []).length;
  });
  console.log('invite overlays in markup', inv);
  await ctx.close();
}
console.log(JSON.stringify(out));
await b.close();
console.log('acceptance ok');
