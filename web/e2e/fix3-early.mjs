// fix3: send toast, `z` undo send and the palette right after load (first 1-3 s), against a fresh
// release mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 <demo binary>
//   node web/e2e/fix3-early.mjs [base]
// 1. Every lazy chunk (`/assets/c/*`) is held back 8 s: a reply sent at once still shows its countdown
//    toast, and `z` cancels it (the toast is in app.js, not a chunk).
// 2. Chunks not held: `Ctrl K` pressed as soon as app.js runs opens the palette fast (the shell
//    preloads the palette chunk with `modulepreload`).
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const b = await chromium.launch();
const results = {};
const fail = [];
const check = (name, ok, info = '') => { results[name] = ok ? `ok ${info}` : `FAIL ${info}`; if (!ok) fail.push(name); };

async function open(hold) {
  const ctx = await b.newContext({ viewport: { width: 1400, height: 900 }, deviceScaleFactor: 1 });
  const p = await ctx.newPage();
  const chunks = [];
  await p.route('**/assets/c/**', async (r) => {
    chunks.push(r.request().url());
    if (hold) await new Promise((res) => setTimeout(res, 8000));
    await r.continue().catch(() => {});
  });
  const t0 = Date.now();
  await p.goto(`${base}/#needs-answer`);
  await p.waitForSelector('#list .thread-row');
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  return { ctx, p, t0, chunks };
}

{
  const { ctx, p, t0 } = await open(true);
  const id = await p.evaluate(() => document.querySelector('#list .thread-row[data-thrid]')?.dataset.thrid ?? null);
  await p.evaluate((i) => window.htmx.ajax('GET', `/compose?thread=${i}`, { target: '#pane', swap: 'innerHTML' }), id);
  await p.waitForSelector('#compose textarea[name=body]');
  await p.click('#compose textarea[name=body]');
  await p.keyboard.type('early undo');
  const sentAt = Date.now() - t0;
  await p.keyboard.press('Control+Enter');
  const toastOk = await p.waitForFunction(() => /Undo/.test(document.querySelector('[data-outbox-id]')?.textContent ?? ''), null, { timeout: 1500 }).then(() => true, () => false);
  check('send toast counts down while chunks are held', toastOk, `(sent ${sentAt} ms after load)`);
  await p.evaluate(() => (document.activeElement instanceof HTMLElement) && document.activeElement.blur());
  await p.keyboard.press('z');
  await p.waitForFunction(() => /Cancelled|Too late/.test(document.querySelector('[data-outbox-id]')?.textContent ?? ''), null, { timeout: 3000 }).catch(() => {});
  const toast = (await p.locator('[data-outbox-id]').textContent().catch(() => '')) ?? '';
  const outbox = await p.evaluate(async () => (await fetch('/outbox/scheduled', { headers: { 'HX-Request': 'true' } })).text());
  check('z right after load undoes the send', /Cancelled/.test(toast) && !outbox.includes('early undo'), `(${Date.now() - t0} ms after load) ${JSON.stringify(toast)}`);
  await ctx.close();
}

{
  const { ctx, p, chunks } = await open(false);
  const preload = await p.evaluate(() => [...document.querySelectorAll('link[rel=modulepreload]')].map((l) => l.getAttribute('href')));
  const t = Date.now();
  await p.keyboard.press('Control+k');
  const shown = await p.waitForSelector('.palette-backdrop', { timeout: 3000 }).then(() => Date.now() - t, () => -1);
  check('shell preloads the palette chunk', preload.some((h) => /\/assets\/c\/palette-/.test(h ?? '')) && chunks.some((u) => /palette-/.test(u)), JSON.stringify(preload));
  check('Ctrl K right after load opens the palette', shown >= 0 && shown < 1000, `(${shown} ms)`);
  await ctx.close();
}

await b.close();
console.log(results);
if (fail.length) { console.log('FAILED:', fail.join(', ')); process.exit(1); }
console.log('PASS');
