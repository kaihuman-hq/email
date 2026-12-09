// fix2 search acceptance against a fresh mock demo (`DEMO_MOCK=1 DEMO_BULK=200`, release build):
//   node web/e2e/fix2-search.mjs http://127.0.0.1:8097
// Checks: a search with 800+ results pages through `snap=` tails (no `offset=`); `#` (delete) on
// page-1 rows, then `Shift G`: no repeated row, none skipped (rows = all results minus deleted);
// inner word: `terly` finds `quarterly` (ladder step 3).
// fix3: a tail whose snapshot is gone answers `HX-Trigger: list-stale` (no rows); a word one edit
// off (`invocie`) shows results for the corrected word (step 5) and names it.
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const out = {};
const ok = (k, cond, info = '') => { out[k] = `${cond ? 'ok' : 'FAIL'}${info ? ' ' + info : ''}`; };
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1400, height: 900 } });
const tails = [];
page.on('request', (r) => { const u = r.url(); if (u.includes('/search?') && /[?&](snap|offset|after)=/.test(u)) tails.push(u.replace(base, '')); });
const ready = () => page.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
const ids = () => page.$$eval('#threads [data-thrid]', (rs) => rs.map((r) => r.dataset.thrid));
const dupes = (a) => a.length - new Set(a).size;

await page.goto(`${base}/`);
await ready();
// Every result id up front (one window, server side).
const all = await page.evaluate(async () => {
  const h = await (await fetch('/search?q=quarterly&limit=1000', { headers: { 'HX-Request': 'true' } })).text();
  return [...h.matchAll(/data-thrid="(\d+)"/g)].map((m) => m[1]);
});
ok('fixture: more than two pages', all.length > 200, `results=${all.length}`);

await page.goto(`${base}/#search?q=quarterly`);
await ready();
await page.waitForSelector('#threads > li.more', { state: 'attached' });
const first = await ids();
ok('page 1 = first 100 of the ranking', first.join() === all.slice(0, 100).join());
// Delete three rows of page 1 (cursor on row 1; `#` moves the cursor on).
for (let i = 0; i < 3; i++) { await page.keyboard.press('#'); await page.waitForTimeout(300); }
await page.waitForTimeout(600);
await page.keyboard.press('Shift+G');
await page.waitForFunction(() => !document.querySelector('#threads > li.more'), null, { timeout: 30000 }).catch(() => {});
const got = await ids();
const gone = first.slice(0, 3);
const want = all.filter((id) => !gone.includes(id));
ok('no tail left', !(await page.$('#threads > li.more')));
ok('no duplicate rows', dupes(got) === 0, `dupes=${dupes(got)}`);
ok('nothing skipped', want.every((id) => got.includes(id)), `rows=${got.length} want=${want.length}`);
ok('snapshot tails only', tails.length > 0 && tails.every((u) => u.includes('snap=') && !u.includes('offset=')), tails.slice(0, 2).join(' '));

// Inner word: `terly` is in no message as a word; ladder step 3 finds `quarterly`.
const inner = await page.evaluate(async () => {
  const h = await (await fetch('/search?q=terly', { headers: { 'HX-Request': 'true' } })).text();
  return [(h.match(/data-thrid="/g) ?? []).length, h.includes('search-notice')];
});
ok('inner word finds the longer word (looser step)', inner[0] > 0 && inner[1], `rows=${inner[0]}`);

// fix3: unknown snapshot key on a tail -> empty answer + list-stale (client refreshes the list).
const stale = await page.evaluate(async () => {
  const r = await fetch('/search?q=quarterly&snap=0000000000000000&n=100', { headers: { 'HX-Request': 'true' } });
  return [r.headers.get('HX-Trigger'), (await r.text()).length];
});
ok('gone snapshot tail asks for a refresh', stale[0] === 'list-stale' && stale[1] === 0, JSON.stringify(stale));

// fix3: typo step.
const typo = await page.evaluate(async () => {
  const h = await (await fetch('/search?q=invocie', { headers: { 'HX-Request': 'true' } })).text();
  return [(h.match(/data-thrid="/g) ?? []).length, h.includes('data-step="5"'), h.includes('data-fixed="invoice"')];
});
ok('typo step finds the corrected word', typo[0] > 0 && typo[1] && typo[2], JSON.stringify(typo));
await browser.close();
console.log(JSON.stringify(out, null, 1));
if (Object.values(out).some((v) => v.startsWith('FAIL'))) process.exitCode = 1;
