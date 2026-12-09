// v22 WP-A: view switches, first row, long tasks, overview size and idle requests. Against the mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/v22-measure.mjs [base]
// Prints one JSON line (median of 5 runs), then PASS/MISS per target (soft: always exits 0).
import { chromium } from 'playwright';

const base = process.argv[2] ?? 'http://127.0.0.1:8097';
const b = await chromium.launch();
// fix2: a sample that timed out (-1) is counted in `misses`, not sorted in: two of five made `g f` read -1.
const med = (a) => { const ok = a.filter((x) => x >= 0); return ok.length ? [...ok].sort((x, y) => x - y)[Math.floor(ok.length / 2)] : -1; };
const misses = {};
const out = {};

async function page(cpu) {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
  const p = await ctx.newPage();
  // APPJS=<file>: serve another build of app.js (A/B of a JS-only change against one server).
  if (process.env.APPJS) await p.route('**/assets/app.js', (r) => r.fulfill({ path: process.env.APPJS, contentType: 'text/javascript' }));
  if (process.env.APPCSS) await p.route('**/assets/app.css', (r) => r.fulfill({ path: process.env.APPCSS, contentType: 'text/css' }));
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
  // fix2: a focused element that left the document (the closed reader's body) swallowed the key.
  const at = () => (document.activeElement?.isConnected ? document.activeElement : document.body);
  const ev = (type, k) => at().dispatchEvent(new KeyboardEvent(type, { key: k, bubbles: true, shiftKey: parts.includes('Shift') }));
  for (const k of parts.filter((x) => x !== 'Shift')) { ev('keydown', k); ev('keyup', k); }
  for (;;) {
    if (f(arg)) return performance.now() - t0;
    await new Promise((r) => requestAnimationFrame(r));
    if (performance.now() - t0 > 5000) return -1;
  }
}, [key, cond.toString(), arg]);

for (const cpu of [1, 4]) {
  const r = { first: [], j: [], enter: [], ga: [], gf: [], go: [], gh: [], ga2: [], gf2: [], e: [] };
  if (cpu === 4) Object.assign(r, { longest: [], ltsum: [], overviewNodes: [] });
  for (let i = 0; i < 5; i++) {
    const { ctx, p } = await page(cpu);
    await p.addInitScript(() => {
      window.__lt = [];
      try {
        new PerformanceObserver((l) => { for (const e of l.getEntries()) if (e.startTime < 3000) window.__lt.push(e.duration); })
          .observe({ type: 'longtask', buffered: true });
      } catch { /* longtask unsupported */ }
    });
    const t0 = Date.now();
    await p.goto(base + '/');
    await p.waitForSelector('#list .thread-row');
    r.first.push(Date.now() - t0);
    // 2500 ms (v21: 400) so the idle-time view prefetch can finish before the key sequence.
    await p.waitForTimeout(2500);
    if (cpu === 4) {
      const lt = await p.evaluate(() => window.__lt ?? []);
      r.longest.push(lt.length ? Math.max(...lt) : 0);
      r.ltsum.push(lt.reduce((a, x) => a + x, 0));
    }
    r.j.push(await timed(p, 'j', () => !!document.querySelector('#list .cursor, #list [aria-selected=true]')));
    await p.waitForTimeout(600); // prefetch of the cursor row
    r.enter.push(await timed(p, 'Enter', () => !!document.querySelector('#pane article.thread')));
    await p.waitForTimeout(500);
    await p.keyboard.press('Escape');
    await p.waitForTimeout(300);
    for (const [k, key, sel] of [['gf', 'f', 'feed'], ['ga', 'a', 'needs-answer'], ['go', 'o', 'quad'], ['gh', 'h', 'today'], ['ga2', 'a', 'needs-answer']]) {
      // fix2: `g` and the second key take the same path (both synthetic, same target), as one chord.
      const ms = await timed(p, `g+${key}`, (s) => s === 'quad' ? !!document.querySelector('#list .quad') : s === 'today' ? !!document.querySelector('#list .today-head') : !!document.querySelector(`#list ul#threads[data-container="${s}"] .thread-row`), sel);
      r[k].push(ms);
      if (k === 'go' && cpu === 4) {
        // Settled (the network answer replaced or confirmed a cached copy); the fragment's nodes, as /overview in v22-r1.
        await p.waitForTimeout(1000);
        r.overviewNodes.push(await p.evaluate(() => document.querySelectorAll('#list *').length));
      }
      await p.waitForTimeout(500);
    }
    // second visit of feed (cache)
    r.gf2.push(await timed(p, 'g+f', () => !!document.querySelector('#list ul#threads[data-container="feed"] .thread-row')));
    await p.waitForTimeout(600);
    const before = await p.locator('#list .thread-row').count();
    r.e.push(await timed(p, 'e', (n) => document.querySelectorAll('#list .thread-row:not(.leaving)').length < n, before));
    await ctx.close();
  }
  for (const [k, v] of Object.entries(r)) {
    const key = k === 'overviewNodes' ? k : `${k}@${cpu}x`;
    out[key] = Math.round(med(v));
    const miss = v.filter((x) => x < 0).length;
    if (miss) misses[key] = miss;
  }
}

// Requests in the first 5 s without input (1x).
{
  const { ctx, p, reqs } = await page(1);
  await p.goto(base + '/');
  await p.waitForSelector('#list .thread-row');
  await p.waitForTimeout(5000);
  out.req5s = reqs.length;
  console.log('requests in first 5 s', reqs.map((x) => `${x.m} ${x.u}`));
  await ctx.close();
}
await b.close();
console.log(JSON.stringify(out));
if (Object.keys(misses).length) console.log('timed out samples (not in the median):', JSON.stringify(misses));

// Soft checks (4x): never asserts, so the numbers are always reported.
const targets = [
  ['g o', 'go@4x', 200], ['g h', 'gh@4x', 100], ['g f', 'gf@4x', 120], ['g f second', 'gf2@4x', 80],
  ['overview nodes', 'overviewNodes', 1800], ['longest task', 'longest@4x', 350], ['first row warm', 'first@4x', 900],
];
for (const [name, key, max] of targets) {
  const v = out[key];
  console.log(`${v >= 0 && v <= max ? 'PASS' : 'MISS'} ${name}: ${v} (target <= ${max})`);
}
