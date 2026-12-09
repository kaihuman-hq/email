// v23 WP-B acceptance against fresh mock demos (each run changes demo data):
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/v23-b.mjs [base] [--only=views|errors|settings|todo]
//   DEMO_MOCK=1 DEMO_SEND_FAILED=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/v23-b.mjs [base] --only=retry
// Prints one JSON object; exits 1 when a check fails.
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const only = process.argv.find((a) => a.startsWith('--only='))?.slice(7);
const run = (n) => (only ? only === n : n !== 'retry');
const b = await chromium.launch();
const results = {};
const fail = [];
const check = (name, ok, info = '') => { results[name] = ok ? `ok ${info}`.trim() : `FAIL ${info}`; if (!ok) fail.push(name); };
const med = (a) => [...a].sort((x, y) => x - y)[Math.floor(a.length / 2)];

async function fresh(cpu = 1, hash = '#needs-answer') {
  const ctx = await b.newContext({ viewport: { width: 1400, height: 900 }, deviceScaleFactor: 1 });
  const p = await ctx.newPage();
  // APPJS / APPCSS=<file>: serve another build (A/B of a browser-only change against one server).
  if (process.env.APPJS) await p.route('**/assets/app.js', (r) => r.fulfill({ path: process.env.APPJS, contentType: 'text/javascript' }));
  if (process.env.APPCSS) await p.route('**/assets/app.css', (r) => r.fulfill({ path: process.env.APPCSS, contentType: 'text/css' }));
  const errors = [];
  const bad = [];
  p.on('console', (m) => { if (m.type() === 'error') errors.push(m.text().slice(0, 160)); });
  p.on('pageerror', (e) => errors.push(`pageerror ${String(e).slice(0, 160)}`));
  p.on('response', (r) => { if (r.status() >= 400) bad.push(`${r.status()} ${r.url().replace(base, '')}`); });
  if (cpu > 1) await (await ctx.newCDPSession(p)).send('Emulation.setCPUThrottlingRate', { rate: cpu });
  await p.goto(`${base}/${hash}`);
  await p.waitForSelector('#list .thread-row');
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await p.waitForTimeout(1500);
  return { ctx, p, errors, bad };
}

// Time from a key chord until `cond` holds (polled each frame in the page).
const timed = (p, keys, cond) => p.evaluate(async ([keys, cond]) => {
  const f = new Function(`return (${cond})()`);
  const t0 = performance.now();
  for (const k of keys) {
    const t = document.activeElement ?? document.body;
    t.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true }));
    t.dispatchEvent(new KeyboardEvent('keyup', { key: k, bubbles: true }));
  }
  for (;;) {
    if (f()) return Math.round(performance.now() - t0);
    await new Promise((r) => requestAnimationFrame(r));
    if (performance.now() - t0 > 8000) return -1;
  }
}, [keys, cond.toString()]);

if (run('views')) {
  const gz = [];
  const gc = [];
  let text = 0;
  let c9 = null;
  for (let i = 0; i < 5; i++) {
    const { ctx, p } = await fresh(4);
    gz.push(await timed(p, ['g', 'z'], () => !!document.querySelector('#list [data-zen-all] .thread-row')));
    await p.keyboard.press('Escape');
    await p.waitForTimeout(800);
    await p.evaluate(() => { location.hash = '#needs-answer'; });
    await p.waitForTimeout(1200);
    gc.push(await timed(p, ['g', 'c'], () => !!document.querySelector('#categories li.cat-row')));
    text = await p.evaluate(() => document.getElementById('categories')?.innerText.length ?? 0);
    if (i === 0) {
      await p.waitForTimeout(600);
      c9 = await timed(p, ['g', 'k'], () => !document.getElementById('categories'));
    }
    await ctx.close();
  }
  check('g z <= 500 ms (4x, median of 5)', med(gz) > 0 && med(gz) <= 500, `${med(gz)} ms ${JSON.stringify(gz)}`);
  check('g c <= 500 ms (4x, median of 5)', med(gc) > 0 && med(gc) <= 500, `${med(gc)} ms ${JSON.stringify(gc)}`);
  check('/categories text < 8k chars', text > 0 && text < 8000, String(text));
  results['C9 g k after g c (ms, -1 = nothing)'] = c9;
}

if (run('errors')) {
  const { ctx, p, errors, bad } = await fresh(1);
  const ids = await p.evaluate(() => [...document.querySelectorAll('#list .thread-row[data-thrid]')].slice(0, 5).map((r) => r.dataset.thrid));
  for (const id of ids) {
    await p.evaluate((i) => window.htmx.ajax('GET', `/threads/${i}`, { target: '#pane', swap: 'innerHTML' }), id);
    await p.waitForSelector(`#pane article[data-thrid="${id}"]`);
    await p.waitForTimeout(700);
  }
  await p.keyboard.press('Escape');
  await p.waitForTimeout(500);
  await p.keyboard.press('c');
  await p.waitForSelector('#compose textarea[name=body]');
  await p.waitForTimeout(1200);
  check('5 threads + composer: 0 console errors', errors.length === 0, JSON.stringify(errors.slice(0, 4)));
  check('5 threads + composer: 0 answers >= 400', bad.length === 0, JSON.stringify(bad.slice(0, 4)));
  await ctx.close();
}

if (run('todo')) {
  const { ctx, p } = await fresh(1);
  const ids = (html) => [...html.matchAll(/data-thrid="(\d+)"/g)].map((m) => m[1]);
  const [search, view] = await p.evaluate(async () => {
    const get = async (u) => (await fetch(u, { headers: { 'HX-Request': 'true' } })).text();
    return [await get('/search?q=is%3Atodo'), await get('/view/todos')];
  });
  const a = [...new Set(ids(search))].sort();
  const v = [...new Set(ids(view))].sort();
  check('is:todo = To do view', a.length > 0 && JSON.stringify(a) === JSON.stringify(v), `${a.length} vs ${v.length}`);
  await ctx.close();
}

if (run('settings')) {
  const { ctx, p, errors, bad } = await fresh(1);
  await p.evaluate(() => window.htmx.ajax('GET', '/settings', { target: '#pane', swap: 'innerHTML' }));
  await p.waitForSelector('#settings select[data-pref]');
  await p.waitForTimeout(600);
  const prefs = async () => p.evaluate(async () => (await fetch('/prefs.json')).json());
  const before = await prefs();
  const names = await p.$$eval('#settings select[data-pref]', (s) => s.map((x) => x.dataset.pref));
  const changed = [];
  for (const n of names) {
    const sel = `#settings select[data-pref="${n}"]`;
    const opts = await p.$$eval(`${sel} option`, (o) => o.map((x) => x.value));
    const cur = await p.inputValue(sel);
    const next = opts.find((o) => o !== cur);
    await p.selectOption(sel, next);
    await p.waitForTimeout(500);
    const now = await prefs();
    if (String(now[n]) === next) changed.push(n);
    await p.selectOption(sel, cur);
    await p.waitForTimeout(400);
  }
  const after = await prefs();
  check('/settings: every control changes its pref', changed.length === names.length, `${changed.length}/${names.length} ${names.filter((n) => !changed.includes(n))}`);
  check('/settings: prefs restored', JSON.stringify(before) === JSON.stringify(after));
  check('/settings: 0 console errors', errors.length === 0, JSON.stringify(errors.slice(0, 4)));
  check('/settings: 0 answers >= 400', bad.length === 0, JSON.stringify(bad.slice(0, 4)));
  await ctx.close();
}

if (run('retry')) {
  const { ctx, p } = await fresh(1);
  await p.evaluate(() => window.htmx.ajax('GET', '/outbox/scheduled', { target: '#pane', swap: 'innerHTML' }));
  await p.waitForSelector('#pane button[hx-post$="/refile"]');
  const t0 = Date.now();
  await p.click('#pane button[hx-post$="/refile"]');
  let gone = -1;
  while (Date.now() - t0 < 3000) {
    if (!(await p.$('#pane button[hx-post$="/refile"]'))) { gone = Date.now() - t0; break; }
    await p.waitForTimeout(50);
  }
  check('Retry: not-filed row gone within 3 s', gone >= 0, `${gone} ms`);
  await ctx.close();
}

console.log(JSON.stringify(results, null, 1));
await b.close();
process.exit(fail.length ? 1 : 0);
