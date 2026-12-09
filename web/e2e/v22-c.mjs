// v22 WP-C acceptance against a fresh mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/v22-c.mjs [base] [--only=sync|offline|conflict|z]
// Drafts on the server (two browser contexts), offline restore, 409 on an older write, `z` undo send.
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const only = process.argv.find((a) => a.startsWith('--only='))?.slice(7);
const b = await chromium.launch();
const results = {};
const fail = [];
const check = (name, ok, info = '') => { results[name] = ok ? 'ok' : `FAIL ${info}`; if (!ok) fail.push(name); };
const settle = (p, ms = 350) => p.waitForTimeout(ms);

async function fresh(hash = '#needs-answer') {
  const ctx = await b.newContext({ viewport: { width: 1400, height: 900 }, deviceScaleFactor: 1 });
  const p = await ctx.newPage();
  await p.goto(`${base}/${hash}`);
  await p.waitForSelector('#list .thread-row');
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await settle(p, 400);
  return { ctx, p };
}
const firstId = (p) => p.evaluate(() => document.querySelector('#list .thread-row[data-thrid]')?.dataset.thrid ?? null);
/** Open thread `id` in the pane and start a reply. */
async function replyTo(p, id) {
  await p.evaluate((i) => window.htmx.ajax('GET', `/threads/${i}`, { target: '#pane', swap: 'innerHTML' }), id);
  await p.waitForSelector(`#pane article[data-thrid="${id}"]`);
  await settle(p, 400);
  await p.keyboard.press('r');
  await p.waitForSelector('#compose textarea[name=body]');
  await settle(p, 600);
}
const body = (p) => p.inputValue('#compose textarea[name=body]');

if (!only || only === 'sync') {
  const A = await fresh();
  const B = await fresh();
  const id = await firstId(A.p);
  await replyTo(A.p, id);
  await A.p.click('#compose textarea[name=body]');
  await A.p.keyboard.press('Control+Home');
  await A.p.keyboard.type('Draft typed on device A ');
  await settle(A.p, 3000);
  await replyTo(B.p, id);
  const inB = await body(B.p);
  check('A types, B opens the same reply: text is there', inB.includes('Draft typed on device A'), JSON.stringify(inB.slice(0, 60)));
  const note = await B.p.locator('#compose .draft-note').textContent().catch(() => '');
  results['B note'] = note?.trim() ?? '';
  await B.p.keyboard.press('Control+Enter');
  await settle(B.p, 1200);
  await A.p.reload();
  await A.p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await settle(A.p, 400);
  await replyTo(A.p, id);
  const inA = await body(A.p);
  check('B sends: A\'s next open has no draft', !inA.includes('Draft typed on device A'), JSON.stringify(inA.slice(0, 60)));
  await A.ctx.close(); await B.ctx.close();
}

if (!only || only === 'offline') {
  const { ctx, p } = await fresh();
  await ctx.route('**/drafts/**', (r) => r.abort());
  const id = await firstId(p);
  await replyTo(p, id);
  await p.click('#compose textarea[name=body]');
  await p.keyboard.press('Control+Home');
  await p.keyboard.type('Offline words ');
  await settle(p, 2800);
  await p.reload();
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await settle(p, 400);
  await replyTo(p, id);
  check('offline PUT failure: text restored from localStorage', (await body(p)).includes('Offline words'));
  await ctx.close();
}

if (!only || only === 'conflict') {
  const { ctx, p } = await fresh();
  const r = await p.evaluate(async () => {
    const put = (body, at) => fetch('/drafts/e2e-conflict', { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ body, fields: {}, updated_at: at }) });
    const a = (await put('newer', 2000)).status;
    const old = await put('older', 1000);
    const c = old.status;
    const got = await (await fetch('/drafts/e2e-conflict')).json();
    await fetch('/drafts/e2e-conflict', { method: 'DELETE' });
    return { a, c, body: got.body };
  });
  check('older PUT gets 409 and does not overwrite', r.a === 204 && r.c === 409 && r.body === 'newer', JSON.stringify(r));
  await ctx.close();
}

if (!only || only === 'z') {
  const { ctx, p } = await fresh();
  const id = await firstId(p);
  await replyTo(p, id);
  await p.keyboard.type('undo me');
  await p.keyboard.press('Control+Enter');
  await p.waitForSelector('[data-outbox-id]');
  await settle(p, 900);
  await p.evaluate(() => (document.activeElement instanceof HTMLElement) && document.activeElement.blur());
  await p.keyboard.press('z');
  await settle(p, 1500);
  const form = await p.locator('#pane #compose').count();
  const toast = (await p.locator('[data-outbox-id]').textContent().catch(() => '')) ?? '';
  const outbox = await p.evaluate(async () => (await fetch('/outbox/scheduled', { headers: { 'HX-Request': 'true' } })).text());
  check('z within the toast time undoes the send', form === 1 && /Cancelled/.test(toast) && !outbox.includes('undo me'), JSON.stringify({ form, toast }));
  // Later: send again, wait the countdown out, then `z` is the list undo.
  await p.click('#compose textarea[name=body]');
  await p.keyboard.press('Control+Enter');
  await p.waitForSelector('[data-outbox-id]');
  const secs = Number(await p.getAttribute('[data-outbox-id]', 'data-seconds')) || 10;
  await settle(p, secs * 1000 + 1500);
  await p.evaluate(() => window.htmx.ajax('GET', '/containers/needs-answer', { target: '#list', swap: 'innerHTML' }).catch(() => {}));
  await p.keyboard.press('Escape');
  await settle(p, 800);
  const before = await p.locator('#list .thread-row').count();
  const sel = await p.evaluate(() => document.querySelector('#list .thread-row.selected')?.dataset.thrid ?? null);
  await p.keyboard.press('e');
  await settle(p, 900);
  await p.keyboard.press('z');
  await settle(p, 1500);
  const back = sel ? await p.locator(`#list .thread-row[data-thrid="${sel}"]`).count() : 0;
  const after = await p.locator('#list .thread-row').count();
  check('z after the toast time is the list undo', back === 1 && after === before, JSON.stringify({ sel, before, after, back }));
  await ctx.close();
}

await b.close();
console.log(JSON.stringify(results, null, 1));
if (fail.length) { console.error('FAILED:', fail.join(', ')); process.exit(1); }
