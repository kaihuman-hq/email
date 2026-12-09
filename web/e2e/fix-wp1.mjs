// fix WP-1 acceptance against a fresh mock demo (`DEMO_MOCK=1 DEMO_BULK=200`):
//   node web/e2e/fix-wp1.mjs http://127.0.0.1:8097
// Checks: `g z` + `Shift G` loads every zen group's tails (keyset `after=`), no duplicate rows;
// Done list: tails use `after=`; `t` (To do) on page-1 rows, then scroll: no repeated row.
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const out = {};
const ok = (k, cond, info = '') => { out[k] = `${cond ? 'ok' : 'FAIL'}${info ? ' ' + info : ''}`; };
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1400, height: 900 } });
const tails = [];
page.on('request', (r) => { const u = r.url(); if (/[?&](after|offset)=/.test(u)) tails.push(u.replace(base, '')); });
const ready = () => page.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
const ids = () => page.$$eval('#threads [data-thrid]', (rs) => rs.map((r) => r.dataset.thrid));
const dupes = (a) => a.length - new Set(a).size;

// Zen: Shift G loads all tails of every group.
await page.goto(`${base}/`);
await ready();
await page.keyboard.press('g');
await page.keyboard.press('z');
await page.waitForSelector('[data-zen-all]');
const before = (await ids()).length;
await page.keyboard.press('Shift+G');
await page.waitForFunction(() => !document.querySelector('#threads li.more'), null, { timeout: 15000 }).catch(() => {});
const zen = await ids();
ok('zen: Shift G leaves no tail', !(await page.$('#threads li.more')));
ok('zen: rows grew', zen.length > before, `${before} -> ${zen.length}`);
ok('zen: no duplicate rows', dupes(zen) === 0, `dupes=${dupes(zen)}`);
ok('zen: keyset tails', tails.some((u) => u.startsWith('/zen?') && u.includes('after=')) && !tails.some((u) => u.startsWith('/zen?') && u.includes('offset=')));

// Done: To do on three rows of page 1 (the thread stays in Done on the server), then page on.
tails.length = 0;
await page.goto(`${base}/#done`);
await ready();
await page.waitForSelector('#threads > li.more', { state: 'attached' });
for (let i = 0; i < 3; i++) { await page.keyboard.press('t'); await page.waitForTimeout(250); }
await page.waitForTimeout(500);
await page.keyboard.press('Shift+G');
await page.waitForFunction(() => !document.querySelector('#threads > li.more'), null, { timeout: 20000 }).catch(() => {});
const done = await ids();
ok('done: no tail left', !(await page.$('#threads > li.more')));
ok('done: no duplicate rows', dupes(done) === 0, `dupes=${dupes(done)} rows=${done.length}`);
ok('done: keyset tails', tails.length > 0 && tails.every((u) => u.includes('after=')), tails.slice(0, 2).join(' '));
await browser.close();
console.log(JSON.stringify(out, null, 1));
if (Object.values(out).some((v) => v.startsWith('FAIL'))) process.exitCode = 1;
