// A failed background refresh (502 / network) never empties or replaces painted list rows.
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 <demo binary>   (fresh or not: read-only)
//   [DIST=web/dist] node web/e2e/list-502.mjs [base]
// Production report: Projects mail rows vanished while Fly restarted (every request 502).
import { chromium } from 'playwright';
import { existsSync } from 'node:fs';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const b = await chromium.launch();
const fail = [];
const check = (name, ok, info = '') => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${name} ${info}`.trim()); if (!ok) fail.push(name); };
const wait = (p, ms) => p.waitForTimeout(ms);

async function open(hash) {
  const ctx = await b.newContext({ viewport: { width: 1400, height: 900 }, deviceScaleFactor: 1 });
  const p = await ctx.newPage();
  const errors = [];
  p.on('pageerror', (e) => errors.push(`${e?.message ?? e} ${e?.stack?.split('\n')[1] ?? ''}`));
  // DIST=<web/dist>: serve that build's assets (A/B of a browser change against one server binary).
  if (process.env.DIST) {
    await p.route('**/assets/**', (r) => {
      const f = `${process.env.DIST}${new URL(r.request().url()).pathname}`;
      return existsSync(f) ? r.fulfill({ path: f }) : r.continue();
    });
  }
  await p.goto(`${base}/${hash}`);
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await wait(p, 800);
  return { ctx, p, errors };
}
const down = (p, status) => p.route(/^(?!.*\/assets\/).*/, (r) => (r.request().resourceType() === 'document' ? r.continue()
  : status ? r.fulfill({ status, contentType: 'text/plain', body: 'Bad Gateway' }) : r.abort('connectionrefused')));
const rowCount = (p, sel) => p.locator(sel).count();
const errBlock = (p) => p.locator('#list .load-error').count();

const projectRows = '#list .proj-mail li[id^="t-"]';

// 1. Projects page: first project's mail rows, then refreshes while the server answers 502 / nothing.
for (const status of [502, 0]) {
  const { ctx, p, errors } = await open('#projects');
  await p.locator('#list [data-project]').first().click().catch(() => undefined);
  await p.waitForSelector(projectRows, { timeout: 5000 }).catch(() => undefined);
  await wait(p, 500);
  const before = await rowCount(p, projectRows);
  check(`projects has rows (${status || 'net'})`, before > 0, `${before}`);
  await down(p, status);
  await p.evaluate(() => { document.body.dispatchEvent(new Event('list-stale')); document.body.dispatchEvent(new Event('mail-changed')); });
  await wait(p, 800);
  await p.evaluate(() => document.dispatchEvent(new CustomEvent('projects-changed')));
  await wait(p, 800);
  check(`projects rows kept after failed refresh (${status || 'net'})`, (await rowCount(p, projectRows)) === before, `${await rowCount(p, projectRows)} of ${before}`);
  check(`projects no error block (${status || 'net'})`, (await errBlock(p)) === 0);
  await p.unroute(/.*/);
  // Back up: a working refresh keeps the mail rows too (the morph must not drop the lazy-loaded part).
  await p.evaluate(() => document.body.dispatchEvent(new Event('list-stale')));
  await wait(p, 1500);
  check(`projects rows after a good refresh (${status || 'net'})`, (await rowCount(p, projectRows)) === before, `${await rowCount(p, projectRows)} of ${before}`);
  check(`no page errors (${status || 'net'})`, errors.length === 0, errors.map(String).join(' | '));
  await ctx.close();
}

// 1b. The page refresh works but the lazy mail part (`/view/project`) fails (server going down
// between the two requests): the morph must not leave an emptied mail part behind.
{
  const { ctx, p, errors } = await open('#projects');
  await p.waitForSelector(projectRows, { timeout: 5000 }).catch(() => undefined);
  await wait(p, 500);
  const before = await rowCount(p, projectRows);
  await p.route(/\/view\/project/, (r) => r.fulfill({ status: 502, contentType: 'text/plain', body: 'Bad Gateway' }));
  await p.evaluate(() => document.body.dispatchEvent(new Event('list-stale')));
  await wait(p, 1500);
  check('projects rows kept when only the mail part fails', before > 0 && (await rowCount(p, projectRows)) === before, `${await rowCount(p, projectRows)} of ${before}`);
  check('no page errors (mail part)', errors.length === 0, errors.join(' | '));
  await ctx.close();
}

// 2. Container list with more than one page loaded (refresh asks `limit=`): failure keeps the rows.
{
  const { ctx, p } = await open('#done');
  // Load page 2 (the demo has 250+ Done threads), so the refresh carries `limit=`.
  for (let i = 0; i < 5 && (await rowCount(p, '#threads li[id^="t-"]')) <= 100; i++) {
    await p.evaluate(() => { const l = document.getElementById('list'); if (l) l.scrollTop = l.scrollHeight; });
    await wait(p, 600);
  }
  const before = await rowCount(p, '#threads li[id^="t-"]');
  await down(p, 502);
  await p.evaluate(() => document.body.dispatchEvent(new Event('list-stale')));
  await wait(p, 800);
  check('container rows kept after 502 refresh', (await rowCount(p, '#threads li[id^="t-"]')) === before && before > 0, `${await rowCount(p, '#threads li[id^="t-"]')} of ${before}`);
  check('container no error block', (await errBlock(p)) === 0);
  await ctx.close();
}

await b.close();
console.log(fail.length ? `FAILED ${fail.length}` : 'all ok');
process.exit(fail.length ? 1 : 0);
