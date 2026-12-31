// native-feel P1 (desktop feels like an app): timing of everyday input at 4x CPU, then the native
// behaviours. Needs a fresh mock demo (it marks mail done).
//   [DIST=web/dist] node web/e2e/native-feel.mjs [base] [cpu=4] [runs=3]
// DIST serves /assets/* from another web build (A/B against one demo binary).
// Timing: `inp` = Event Timing duration (key or click until the next painted frame, as Chrome's
// INP), `vis` = until the target is painted; median of runs; PASS / MISS per budget (soft).
// Behaviour checks (history, title, right click, tooltips, cursor) fail the script.
import { chromium } from 'playwright';
import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';

const base = process.argv[2] ?? 'http://127.0.0.1:8097';
const rate = Number(process.argv[3] ?? 4);
const runs = Number(process.argv[4] ?? 3);
const b = await chromium.launch();

async function dist(p) {
  if (!process.env.DIST) return;
  await p.route(/\/assets\/(.*)$/, (r) => {
    const f = process.env.DIST + new URL(r.request().url()).pathname;
    if (!existsSync(f)) return r.continue();
    return r.fulfill({ path: f, contentType: f.endsWith('.css') ? 'text/css' : f.endsWith('.js') ? 'text/javascript' : undefined });
  });
}

async function open(ctx) {
  const p = await ctx.newPage();
  await dist(p);
  const cdp = await ctx.newCDPSession(p);
  await p.goto(base + '/#needs-answer');
  await p.waitForSelector('#list .thread-row');
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await p.waitForTimeout(3000);
  if (rate > 1) await cdp.send('Emulation.setCPUThrottlingRate', { rate });
  return p;
}

// [label, budget ms (inp or vis), action, painted-when (for vis)]
const k = (key) => (p) => p.keyboard.press(key);
const chord = (a, c) => async (p) => { await p.keyboard.press(a); await p.keyboard.press(c); };
const steps = [
  ['j cursor down', 40, k('j')],
  ['Enter open thread', 120, k('Enter'), "!!document.querySelector('#app.has-pane #pane article')"],
  ['j next thread in reader', 120, k('j')],
  ['Esc back to list', 60, k('Escape'), "!document.querySelector('#app.has-pane')"],
  ['e Done', 80, k('e')],
  ['g f Feed (cached)', 200, chord('g', 'f'), "location.hash.startsWith('#feed') && !!document.querySelector('#list .thread-row')"],
  ['g o Overview', 300, chord('g', 'o'), "!!document.querySelector('#list .quad .thread-row')"],
  ['Ctrl K palette', 60, k('Control+k'), "!!document.querySelector('.palette-backdrop:not([hidden]) .palette input')"],
  ['Esc palette', 40, k('Escape')],
  ['c compose', 150, k('c'), "!!document.querySelector('#compose')"],
  ['Esc compose', 80, k('Escape')],
];
const all = new Map();
for (let r = 0; r < runs; r++) {
  const ctx = await b.newContext({ viewport: { width: 1440, height: 900 } });
  const p = await open(ctx);
  await p.evaluate(() => {
    window.__ev = [];
    new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__ev.push(e.duration); }).observe({ type: 'event', durationThreshold: 16 });
  });
  for (const [label, , act, pred] of steps) {
    await p.evaluate(() => { window.__mark = performance.now(); window.__ev.length = 0; });
    await act(p);
    let vis = null;
    if (pred) {
      vis = await p.evaluate(async (src) => {
        const f = new Function('return ' + src);
        while (!f()) { await new Promise((res) => requestAnimationFrame(res)); if (performance.now() - window.__mark > 6000) return -1; }
        await new Promise((res) => requestAnimationFrame(() => setTimeout(res, 0)));
        return performance.now() - window.__mark;
      }, pred);
    }
    await p.waitForTimeout(700);
    const inp = await p.evaluate(() => Math.max(0, ...window.__ev));
    if (!all.has(label)) all.set(label, []);
    all.get(label).push(vis ?? inp);
  }
  await ctx.close();
}
const med = (a) => [...a].sort((x, y) => x - y)[Math.floor(a.length / 2)];
console.log(`timing at ${rate}x CPU, median of ${runs} (ms):`);
for (const [label, budget] of steps) {
  const m = med(all.get(label));
  console.log(`${m <= budget ? 'PASS' : 'MISS'} ${label.padEnd(26)} ${String(Math.round(m)).padStart(5)}  budget ${budget}`);
}

// Behaviour (1x CPU).
const ctx = await b.newContext({ viewport: { width: 1440, height: 900 } });
const p = await ctx.newPage();
await dist(p);
await p.goto(base + '/#needs-answer');
await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
await p.waitForTimeout(3000);
const at = () => p.evaluate(() => ({ hash: location.hash, pane: document.querySelector('#app.has-pane #pane article')?.dataset.thrid ?? null, title: document.title }));
await chord('g', 'f')(p); await p.waitForTimeout(700);
assert.match((await at()).title, /Feed · /, 'title names the view');
await p.keyboard.press('j'); await p.keyboard.press('Enter'); await p.waitForTimeout(800);
const reading = await at();
assert.ok(reading.pane, 'a thread is open');
assert.ok(!/Feed · /.test(reading.title), 'title names the thread');
await p.goBack(); await p.waitForTimeout(700);
assert.deepEqual([(await at()).hash, (await at()).pane], ['#feed', null], 'Back closes the reader');
await p.goForward(); await p.waitForTimeout(900);
assert.equal((await at()).pane, reading.pane, 'Forward opens it again');
await p.keyboard.press('Escape'); await p.waitForTimeout(600);
await p.goBack(); await p.waitForTimeout(800);
assert.equal((await at()).hash, '#needs-answer', 'Back after Esc steps to the previous view');
const row = p.locator('#list .thread-row:not(.stack-head):visible').nth(1);
assert.equal(await row.evaluate((r) => getComputedStyle(r).cursor), 'default', 'rows use the arrow');
await row.click({ button: 'right', position: { x: 300, y: 20 } }); await p.waitForTimeout(600);
const menu = await p.evaluate(() => { const m = document.getElementById('row-menu'); return { open: m.matches(':popover-open'), first: m.querySelector('[role=menuitem]:not([hidden])')?.dataset.act }; });
assert.deepEqual(menu, { open: true, first: 'done' }, 'right click opens the row menu with Done first');
await p.keyboard.press('Escape'); await p.waitForTimeout(300);
await p.hover('#bar [title*="(c)"], #bar [data-tip*="(c)"]'); await p.waitForTimeout(800);
assert.match(await p.evaluate(() => document.querySelector('.tip:popover-open')?.textContent ?? ''), /Compose\s*C/, 'quick tooltip with its key');
const tipOpen = () => p.evaluate(() => !!document.querySelector('.tip:popover-open'));
const nav = await p.locator('#sidebar [data-tip^="Screener:"], #sidebar [title^="Screener:"]').first().boundingBox();
await p.mouse.move(nav.x + 20, nav.y + 10); await p.waitForTimeout(800);
assert.ok(await p.evaluate(() => document.querySelector('.tip:popover-open')?.getBoundingClientRect().left >= document.querySelector('#sidebar').getBoundingClientRect().right - 16), 'sidebar tip beside the row');
await p.mouse.move(-20, nav.y + 10); await p.waitForTimeout(200);
assert.equal(await tipOpen(), false, 'tooltip goes when the pointer leaves the window');
await p.mouse.move(nav.x + 20, nav.y + 10); await p.waitForTimeout(100); await p.mouse.move(-20, nav.y + 10); await p.waitForTimeout(800);
assert.equal(await tipOpen(), false, 'no tooltip after leaving during its delay');
console.log('PASS behaviour: title, Back / Forward, arrow cursor, right-click menu, tooltip');
await b.close();
