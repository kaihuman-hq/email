// v21 WP-A acceptance against the mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/v21-a.mjs [base] [--only=step0]
// Step 0 reproduces R1 T3 (cursor lost after `e` / a stack removal) and T5 (empty list after 8 fast deletes).
import { chromium } from 'playwright';
import assert from 'node:assert/strict';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const only = process.argv.find((a) => a.startsWith('--only='))?.slice(7);
const b = await chromium.launch();
const results = {};
const fail = [];
const check = (name, ok, info = '') => { results[name] = ok ? 'ok' : `FAIL ${info}`; if (!ok) fail.push(name); };

async function fresh(hash) {
  const ctx = await b.newContext({ viewport: { width: 1400, height: 900 }, deviceScaleFactor: 1 });
  const p = await ctx.newPage();
  if (process.env.APPJS) await p.route('**/assets/app.js', (r) => r.fulfill({ path: process.env.APPJS, contentType: 'text/javascript' }));
  if (process.env.APPCSS) await p.route('**/assets/app.css', (r) => r.fulfill({ path: process.env.APPCSS, contentType: 'text/css' }));
  await p.goto(`${base}/${hash}`);
  await p.waitForSelector('#list .thread-row');
  // theme-init.js paints boot rows before app.js runs: wait until the key handlers are mounted.
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await p.waitForTimeout(400);
  return { ctx, p };
}
const selected = (p) => p.evaluate(() => {
  const s = document.querySelector('#list .thread-row.selected');
  return s && !s.closest('.leaving') && s.offsetParent ? (s.dataset.thrid ?? `stack:${s.closest('li.stack')?.dataset.stack}`) : null;
});
const settle = (p, ms = 350) => p.waitForTimeout(ms);

if (!only || only === 'step0') {
  // T3a: first `e` on a fresh list.
  {
    const { ctx, p } = await fresh('#needs-answer');
    await p.keyboard.press('e');
    await settle(p);
    check('T3 cursor after first e', !!(await selected(p)), String(await selected(p)));
    await ctx.close();
  }
  // T3b: Done on a stack head (whole stack leaves).
  {
    const { ctx, p } = await fresh('#feed');
    const head = p.locator('#list .stack-head').first();
    if (await head.count()) {
      await head.click({ position: { x: 5, y: 5 } }).catch(() => {});
      await p.evaluate(() => { const h = document.querySelector('#list .stack-head'); document.querySelectorAll('#list .selected').forEach((x) => x.classList.remove('selected')); h.classList.add('selected'); });
      await p.keyboard.press('e');
      await settle(p, 600);
      check('T3 cursor after stack e', !!(await selected(p)), String(await selected(p)));
    } else check('T3 cursor after stack e', false, 'no stack in feed');
    await ctx.close();
  }
  // T5: 8 fast deletes in the long Done list.
  {
    const { ctx, p } = await fresh('#done');
    for (let i = 0; i < 8; i++) await p.keyboard.press('#');
    await settle(p, 2500);
    const n = await p.locator('#list .thread-row:not(.leaving *)').count();
    check('T5 rows left after 8 deletes', n > 50, `rows=${n}`);
    check('T5 cursor after 8 deletes', !!(await selected(p)));
    await ctx.close();
  }
}

const shots = 'docs/design/v21';
const shot = async (p, name) => {
  for (const scheme of ['light', 'dark']) {
    await p.emulateMedia({ colorScheme: scheme });
    await p.waitForTimeout(150);
    await p.screenshot({ path: `${shots}/a-${name}${scheme === 'dark' ? '-dark' : ''}.png` });
  }
  await p.emulateMedia({ colorScheme: 'light' });
};
const shotCtx = () => b.newContext({ viewport: { width: 1400, height: 900 }, deviceScaleFactor: 2 });
const open2x = async (hash) => {
  const ctx = await shotCtx();
  const p = await ctx.newPage();
  await p.goto(`${base}/${hash}`);
  await p.waitForSelector('#list .thread-row');
  // theme-init.js paints boot rows before app.js runs: wait until the key handlers are mounted.
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await p.waitForTimeout(400);
  return { ctx, p };
};
const toastText = (p) => p.evaluate(() => document.getElementById('toast-root')?.textContent ?? '');
const keyCount = {};
const press = async (p, k, tag) => { keyCount[tag] = (keyCount[tag] ?? 0) + 1; await p.keyboard.press(k); };

// Screener: one key per sender (the demo has 4 or more), y / b alternating; `e` moves nothing.
if (!only || only === 'screener') {
  const { ctx, p } = await open2x('#screener');
  const n0 = await p.locator('#list .screener-row').count();
  await p.keyboard.press('e');
  await settle(p, 300);
  check('screener e moves nothing', (await p.locator('#list .screener-row').count()) === n0 && /Decide first/.test(await toastText(p)));
  await shot(p, 'screener-keys');
  for (let i = 0; i < n0; i++) { const k = i % 2 ? 'b' : 'y'; await press(p, k, 'screener'); await settle(p, 400); }
  await settle(p, 1500);
  const left = await p.locator('#list .screener-row').count();
  check('screener decided with keys', n0 >= 4 && left === 0 && keyCount.screener === n0, `n0=${n0} left=${left}`);
  results['screener keys'] = keyCount.screener;
  await ctx.close();
}

// Label picker: `l` Fin Enter applies Finance, no label "Fin".
if (!only || only === 'label') {
  const labels = async () => (await (await fetch(`${base}/labels`, { headers: { Accept: 'application/json' } })).json());
  const before = (await labels()).find((l) => l.name === 'Finance')?.threads ?? 0;
  const { ctx, p } = await open2x('#needs-answer');
  await p.keyboard.press('l');
  await p.keyboard.type('Fin');
  await settle(p, 300);
  await shot(p, 'label-picker');
  await p.keyboard.press('Enter');
  await settle(p, 800);
  const after = await labels();
  const open = await p.locator('.palette-backdrop:not([hidden]) .palette').count();
  check('label Fin applies Finance', (after.find((l) => l.name === 'Finance')?.threads ?? 0) === before + 1 && !after.some((l) => l.name === 'Fin') && open === 0,
    JSON.stringify({ before, after: after.find((l) => l.name === 'Finance'), open }));
  await ctx.close();
}

// 30 mixed removals: a selected row after every one; `z` lands on the restored row.
if (!only || only === 'removals') {
  const { ctx, p } = await fresh('#needs-answer');
  let lost = 0;
  let n = 0;
  const plan = [['#feed', ['e', 'e', 'head', '#', 'm', 'e']], ['#done', ['#', '#', '#', 'm', '#', '#']], ['#needs-answer', ['e', '#', 'w', 'e', 'm', 'e']], ['#feed', ['head', 'e', '#', 'e', 'e', 'w']], ['#done', ['#', '#', 'w', '#', '#', '#']]];
  for (const [view, ks] of plan) {
    await p.goto(`${base}/${view}`);
    await p.reload();
    await p.waitForSelector('#list .thread-row');
    await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
    await settle(p, 400);
    for (const k of ks) {
      if (k === 'head') {
        const ok = await p.evaluate(() => { const h = document.querySelector('#list .stack-head'); if (!h) return false; document.querySelectorAll('#list .selected').forEach((x) => x.classList.remove('selected')); h.classList.add('selected'); return true; });
        await p.keyboard.press('e');
        void ok;
      } else if (k === 'm') {
        await p.keyboard.press('m');
        await settle(p, 200);
        await p.keyboard.press('ArrowDown');
        await p.keyboard.press('Enter');
      } else await p.keyboard.press(k);
      n++;
      await settle(p, n % 7 === 0 ? 4500 : 300);
      if (!(await selected(p))) lost++;
    }
  }
  check('30 removals keep a cursor', n === 30 && lost === 0, `n=${n} lost=${lost}`);
  // Undo: cursor on the restored row.
  const was = await selected(p);
  await p.keyboard.press('#');
  await settle(p, 500);
  await p.keyboard.press('z');
  await settle(p, 2500);
  check('z lands on the restored row', (await selected(p)) === was, `${was} vs ${await selected(p)}`);
  await ctx.close();
}

// After send: r, text, Ctrl+Enter -> next thread open, answered one in Done; undo brings both back.
if (!only || only === 'send') {
  const { ctx, p } = await open2x('#needs-answer');
  const html = async (c) => (await fetch(`${base}/containers/${c}?limit=500`, { headers: { 'HX-Request': 'true' } })).text();
  const id = await selected(p);
  await p.keyboard.press('Enter');
  await p.waitForSelector('#pane article[data-thrid]');
  await settle(p, 400);
  await p.keyboard.press('r');
  await p.waitForSelector('#compose textarea[name=body]');
  await settle(p, 300);
  await p.keyboard.type('ok thanks');
  await shot(p, 'after-send');
  await p.keyboard.press('Control+Enter');
  await settle(p, 1200);
  const openNow = await p.evaluate(() => document.querySelector('#pane article[data-thrid]')?.dataset.thrid ?? null);
  const inDone = (await html('done')).includes(`data-thrid="${id}"`);
  check('send and Done: next thread open, answered one in Done', !!openNow && openNow !== id && inDone, JSON.stringify({ id, openNow, inDone }));
  await p.click('[data-outbox-id] button');
  await settle(p, 1500);
  const back = (await html('needs-answer')).includes(`data-thrid="${id}"`);
  const form = await p.locator('#pane #compose').count();
  check('undo send: thread back, form back', back && form === 1, JSON.stringify({ back, form }));
  await ctx.close();
}

// Help: generated from the keymap.
if (!only || only === 'help') {
  const { ctx, p } = await open2x('#needs-answer');
  await p.keyboard.press('?');
  await settle(p, 300);
  const kbds = await p.evaluate(() => [...document.querySelectorAll('#help .keys li, #help .keys tr, #help .keys dt, #help .keys div')].map((x) => x.textContent?.replace(/\s+/g, ' ').trim() ?? ''));
  const text = kbds.join('\n');
  const want = ['g x', 'g c', 'y', 'Shift D', 'u', 'i'];
  const missing = want.filter((k) => !text.includes(k));
  const jk = (text.match(/J K|J \/ K/g) ?? []).length;
  check('help lists the v21 keys', missing.length === 0, missing.join(','));
  results['help J K rows'] = jk;
  await shot(p, 'help');
  await ctx.close();
}

console.log(JSON.stringify(results, null, 1));
await b.close();
if (fail.length) { console.error('failed:', fail.join(', ')); process.exit(1); }
