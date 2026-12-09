// v23 WP-A acceptance (list paging, composer, phone / inline reply) against a fresh mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/v23-a.mjs [base] [--only=paging|shift|listeners|mode|phone|desk]
// Real keys throughout. `paging` and `shift` delete Done rows (in that order: counts carry over).
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const only = process.argv.find((a) => a.startsWith('--only='))?.slice(7);
const run = (name) => !only || only === name;
const b = await chromium.launch();
const results = {};
const fail = [];
const check = (name, ok, info = '') => { results[name] = ok ? `ok ${info}`.trim() : `FAIL ${info}`; if (!ok) fail.push(name); };
const settle = (p, ms = 350) => p.waitForTimeout(ms);

async function fresh(hash, viewport = { width: 1400, height: 900 }, extra = {}) {
  const ctx = await b.newContext({ viewport, deviceScaleFactor: 1, ...extra });
  const p = await ctx.newPage();
  const net = { bad: [], offsets: [] };
  p.on('response', (r) => {
    const u = new URL(r.url());
    if (u.origin !== new URL(base).origin) return;
    if (r.status() >= 400) net.bad.push(`${r.status()} ${u.pathname}${u.search}`);
    const o = u.searchParams.get('offset');
    if (o !== null) net.offsets.push(`${u.pathname}:${o}`);
  });
  await p.goto(`${base}/${hash}`);
  await p.waitForSelector('#list .thread-row');
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await p.waitForSelector('#list .thread-row.selected', { timeout: 5000 }).catch(() => {});
  await settle(p, 400);
  return { ctx, p, net };
}

/** Scroll `#list` to the end until no tail is left (or it stops growing). */
async function scrollToEnd(p) {
  for (let i = 0, last = -1; i < 30; i++) {
    const n = await p.evaluate(() => {
      const l = document.getElementById('list');
      l.scrollTop = l.scrollHeight;
      return document.querySelectorAll('#list .thread-row').length;
    });
    await settle(p, 500);
    const tail = await p.locator('#threads > li.more').count();
    if (!tail && n === last) break;
    last = n;
  }
}
const ids = (p) => p.evaluate(() => [...document.querySelectorAll('#list .thread-row[data-thrid]:not(.stack-head)')]
  .filter((r) => !r.closest('.leaving')).map((r) => r.dataset.thrid));
const dupes = (xs) => xs.length - new Set(xs).size;
const onceEach = (xs) => xs.length === new Set(xs).size;
/** Open the first plain (not stacked) thread of the list in the reader. */
async function openPlain(p) {
  await p.evaluate(() => document.querySelector('#threads > li:not(.stack) > .thread-row[data-thrid] a.line')?.click());
  await p.waitForSelector('#pane article[data-thrid] #reply-slot', { state: 'attached' });
  await settle(p, 400);
}
const top = async (p) => { await p.keyboard.press('Home'); await settle(p, 150); };

let doneTotal = 0;
if (run('paging')) {
  // C1 + C2: all pages, 3 deletes, the 4 s settle refresh (limit), scroll again.
  const { ctx, p, net } = await fresh('#done');
  await scrollToEnd(p);
  const before = await ids(p);
  doneTotal = new Set(before).size;
  await top(p);
  for (let i = 0; i < 3; i++) { await p.keyboard.press('#'); await settle(p, 250); }
  await settle(p, 5000);
  await scrollToEnd(p);
  const after = await ids(p);
  check('paging: no answer >= 400', net.bad.length === 0, net.bad.join(', '));
  check('paging: no duplicate rows', dupes(after) === 0, `dupes=${dupes(after)}`);
  check('paging: unique = loaded - 3', new Set(after).size === doneTotal - 3, `before=${doneTotal} after=${new Set(after).size}`);
  check('paging: each offset once', onceEach(net.offsets), net.offsets.join(' '));
  check('paging: no error block', !(await p.locator('#list .list-error, #list [data-list-error]').count()));
  await ctx.close();
}

if (run('shift')) {
  // C3: 3 deletes on page 1, then page through at once (inside the settle window).
  const { ctx, p, net } = await fresh('#done');
  const expect = doneTotal ? doneTotal - 6 : null;
  for (let i = 0; i < 3; i++) { await p.keyboard.press('#'); await settle(p, 200); }
  await scrollToEnd(p);
  const got = await ids(p);
  check('shift: no duplicate rows', dupes(got) === 0, `dupes=${dupes(got)}`);
  check('shift: no row skipped', expect === null || new Set(got).size === expect, `expect=${expect} got=${new Set(got).size}`);
  check('shift: no answer >= 400', net.bad.length === 0, net.bad.join(', '));
  check('shift: each offset once', onceEach(net.offsets), net.offsets.join(' '));
  await ctx.close();
}

if (run('listeners')) {
  // C4: window `outbox-cancelled` listeners after 20 composer opens + 20 inline replies.
  const { ctx, p } = await fresh('#needs-answer');
  await p.addInitScript(() => {
    window.__oc = 0;
    const add = window.addEventListener.bind(window);
    window.addEventListener = (t, ...r) => { if (t === 'outbox-cancelled') window.__oc++; return add(t, ...r); };
  });
  await p.reload();
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await p.waitForSelector('#list .thread-row.selected', { timeout: 5000 }).catch(() => {});
  await settle(p, 400);
  for (let i = 0; i < 20; i++) {
    await p.keyboard.press('c');
    await p.waitForSelector('#pane #compose');
    await settle(p, 150);
    await p.keyboard.press('Escape');
    await settle(p, 200);
  }
  await openPlain(p);
  for (let i = 0; i < 20; i++) {
    await p.keyboard.press('r');
    const ok = await p.waitForSelector('#reply-slot #compose.inline textarea[name=body]', { timeout: 5000 }).then(() => true, () => false);
    if (!ok) { check('listeners: inline reply opens', false, `iteration ${i}, focus=${await p.evaluate(() => document.activeElement?.id || document.activeElement?.tagName)}`); break; }
    await settle(p, 150);
    await p.keyboard.press('Escape'); // closes the form, the reader stays
    await settle(p, 200);
  }
  const n = await p.evaluate(() => window.__oc);
  check('listeners: outbox-cancelled <= 2', n <= 2, `n=${n}`);
  await ctx.close();
}

if (run('mode')) {
  // C5: a saved Reply draft, then `a`: Reply all with the text kept.
  const { ctx, p } = await fresh('#needs-answer');
  await openPlain(p);
  await p.keyboard.press('r');
  await p.waitForSelector('#reply-slot #compose.inline textarea[name=body]');
  await settle(p, 300);
  await p.keyboard.type('Draft text v23');
  await settle(p, 2600);
  await p.keyboard.press('Escape');
  await settle(p, 400);
  await p.keyboard.press('a');
  await p.waitForSelector('#reply-slot #compose.inline textarea[name=body]');
  await settle(p, 800);
  const g = await p.evaluate(() => ({
    mode: document.querySelector('#compose input[name=mode]:checked')?.value,
    body: document.querySelector('#compose textarea[name=body]')?.value ?? '',
  }));
  check('mode: Reply all wins over the saved Reply', g.mode === 'all', `mode=${g.mode}`);
  check('mode: draft text kept', g.body.includes('Draft text v23'));
  // Clean up the draft so later runs start empty.
  await p.locator('#compose [data-discard-draft]').click().catch(() => {});
  await ctx.close();
}

const geo = (p) => p.evaluate(() => {
  const r = (s) => document.querySelector(s)?.getBoundingClientRect();
  const body = r('#reply-slot #compose textarea[name=body]');
  const send = r('#reply-slot #compose button[type=submit]');
  const foot = r('#reply-slot #compose .sheet-foot');
  const sc = document.querySelector('#pane .thread-body')?.getBoundingClientRect();
  const visBottom = Math.min(body.bottom, foot.top, sc?.bottom ?? innerHeight);
  return { top: Math.round(body.top), h: Math.round(body.height), vis: Math.round(visBottom - Math.max(body.top, sc?.top ?? 0)), sendBottom: Math.round(send.bottom), vh: innerHeight };
});

if (run('phone')) {
  const phone = [{ width: 390, height: 844 }, { hasTouch: true, isMobile: true }];
  {
    const { ctx, p } = await fresh('#needs-answer', ...phone);
    await p.locator('#threads > li:not(.stack) > .thread-row[data-thrid] a.line').first().tap();
    await p.waitForSelector('#pane article[data-thrid] #reply-slot', { state: 'attached' });
    await settle(p, 400);
    await p.keyboard.press('r');
    await p.waitForSelector('#reply-slot #compose.inline textarea[name=body]');
    await settle(p, 500);
    const g = await geo(p);
    check('phone: body top < 600', g.top < 600, JSON.stringify(g));
    check('phone: body >= 100 px visible', g.vis >= 100, JSON.stringify(g));
    const lone = await p.evaluate(() => [...document.querySelectorAll('#reply-slot .sheet-foot .after-note')].some((e) => e.getClientRects().length));
    check('phone: no lone "then Done"', !lone);
    await ctx.close();
  }
  {
    const { ctx, p } = await fresh('#screener', ...phone);
    const bar = await p.evaluate(() => { const f = document.getElementById('screener-bulk'); return !!f && f.getClientRects().length > 0; });
    check('phone: no bulk bar without a selection', !bar);
    const box = p.locator('#list input.pick[form=screener-bulk]').first();
    if (await box.count()) {
      await box.evaluate((el) => { el.checked = true; el.dispatchEvent(new Event('change', { bubbles: true })); });
      await settle(p, 200);
      const shown = await p.evaluate(() => document.getElementById('screener-bulk')?.getClientRects().length > 0);
      check('phone: bulk bar with a selection', shown);
    }
    await ctx.close();
  }
}

if (run('desk')) {
  const { ctx, p } = await fresh('#needs-answer', { width: 1280, height: 800 });
  await p.evaluate(() => document.querySelector('#threads > li:not(.stack) > .thread-row[data-thrid] a.line')?.click());
  await p.waitForSelector('#pane article[data-thrid] #reply-slot', { state: 'attached' });
  await settle(p, 400);
  await p.keyboard.press('r');
  await p.waitForSelector('#reply-slot #compose.inline textarea[name=body]');
  await settle(p, 500);
  const g = await geo(p);
  check('desk: Send bottom <= 800', g.sendBottom <= 800, JSON.stringify(g));
  check('desk: body >= 110 px visible', g.vis >= 110, JSON.stringify(g));
  await ctx.close();
}

console.log(JSON.stringify(results, null, 1));
await b.close();
if (fail.length) { console.error('failed:', fail.join(', ')); process.exit(1); }
