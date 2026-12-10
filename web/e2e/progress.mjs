// Progress system acceptance against a fresh mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/progress.mjs [base]
// Slow POST /send (route delay): within 300 ms of Send the button is busy ("Sending…"), the top bar
// shows and the status pill names the stage; uploads in flight make the send wait and go by itself;
// a failed send keeps an error pill with Retry.
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const b = await chromium.launch();
const results = {};
const fail = [];
const check = (name, ok, info = '') => { results[name] = ok ? 'ok' : `FAIL ${info}`; if (!ok) fail.push(name); };

async function fresh() {
  const ctx = await b.newContext({ viewport: { width: 1400, height: 900 }, deviceScaleFactor: 1 });
  const p = await ctx.newPage();
  await p.goto(`${base}/#needs-answer`);
  await p.waitForSelector('#list .thread-row');
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await p.waitForTimeout(400);
  return { ctx, p };
}
async function compose(p, to, separate) {
  await p.keyboard.press('c');
  await p.waitForSelector('#compose input[name=to]');
  await p.fill('#compose input[name=to]', to);
  await p.fill('#compose input[name=subject]', 'Progress check');
  await p.fill('#compose textarea[name=body]', 'Hello');
  if (separate) await p.check('#compose input[name=separate]');
  await p.waitForTimeout(300);
}
/** Click Send and accept the send-check dialog; resolves to the time the request was released. */
async function send(p) {
  await p.click('#compose button[type=submit]');
  const go = p.locator('dialog.send-check .btn-primary');
  if (await go.isVisible({ timeout: 500 }).catch(() => false)) await go.click();
  return Date.now();
}
const state = (p) => p.evaluate(() => {
  const btn = document.querySelector('#compose button[type=submit]');
  return {
    busy: btn?.getAttribute('aria-busy') ?? null,
    label: btn?.textContent?.trim() ?? '',
    bar: document.getElementById('progress-bar')?.classList.contains('on') ?? false,
    pill: document.querySelector('#progress-root .progress-pill')?.textContent?.trim() ?? '',
    bad: !!document.querySelector('#progress-root .progress-pill.bad'),
  };
});

// 1. Slow send to 4 recipients, separately.
{
  const { ctx, p } = await fresh();
  await p.route('**/send', async (r) => { await new Promise((res) => setTimeout(res, 3000)); await r.continue(); });
  await compose(p, 'a@example.com, b@example.com, c@example.com, d@example.com', true);
  const t0 = await send(p);
  await p.waitForFunction(() => document.getElementById('progress-bar')?.classList.contains('on')
    && document.querySelector('#progress-root .progress-pill'), null, { timeout: 2000 }).catch(() => undefined);
  const ms = Date.now() - t0;
  const s = await state(p);
  check('button busy', s.busy === 'true' && /Sending/.test(s.label), JSON.stringify(s));
  check('top bar on', s.bar, JSON.stringify(s));
  check('pill names 4 recipients', /Sending to 4 recipients/.test(s.pill), s.pill);
  check('all within 300 ms', ms <= 300, `${ms} ms`);
  results['feedback ms'] = ms;
  await p.waitForSelector('#toast-root .toast', { timeout: 8000 }).catch(() => undefined);
  await p.waitForTimeout(400);
  const after = await state(p);
  check('pill gone, undo toast shown', !after.pill && !!(await p.locator('#toast-root .toast').count()), JSON.stringify(after));
  await ctx.close();
}

// 2. Send while an upload is in flight: waits, then goes by itself.
{
  const { ctx, p } = await fresh();
  let sent = 0;
  await p.route('**/uploads**', async (r) => { await new Promise((res) => setTimeout(res, 2000)); await r.continue(); });
  await p.route('**/send', async (r) => { sent++; await r.continue(); });
  await compose(p, 'a@example.com', false);
  await p.setInputFiles('#compose [data-attach-input]', { name: 'pic.png', mimeType: 'image/png', buffer: Buffer.alloc(2048, 1) });
  await p.waitForTimeout(100);
  await send(p);
  await p.waitForTimeout(350);
  const s = await state(p);
  check('waits for uploads', /Waiting for uploads/.test(s.pill) && s.busy === 'true' && sent === 0, JSON.stringify({ ...s, sent }));
  await p.waitForFunction(() => document.querySelector('#toast-root .toast'), null, { timeout: 8000 }).catch(() => undefined);
  check('sent after the upload', sent === 1, `sent=${sent}`);
  await ctx.close();
}

// 3. A failed send: error pill with Retry, button restored.
{
  const { ctx, p } = await fresh();
  await p.route('**/send', (r) => r.fulfill({ status: 500, body: 'boom' }));
  await compose(p, 'a@example.com', false);
  await send(p);
  await p.waitForSelector('#progress-root .progress-pill.bad', { timeout: 3000 }).catch(() => undefined);
  const s = await state(p);
  const retry = await p.locator('#progress-root .progress-pill.bad button', { hasText: 'Retry' }).count();
  check('error pill with Retry', s.bad && retry === 1 && /failed/.test(s.pill), JSON.stringify(s));
  check('button restored', s.busy === null && /Send/.test(s.label) && !/Sending/.test(s.label), JSON.stringify(s));
  await p.waitForTimeout(3000);
  check('error stays visible', (await state(p)).bad);
  await ctx.close();
}

await b.close();
console.log(JSON.stringify(results, null, 1));
if (fail.length) { console.error('FAILED:', fail.join(', ')); process.exit(1); }
