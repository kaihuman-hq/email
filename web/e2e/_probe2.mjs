import { chromium } from 'playwright';
const b = await chromium.launch();
for (let i = 0; i < 3; i++) {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 800 } }); const p = await ctx.newPage();
  const cdp = await ctx.newCDPSession(p); await cdp.send('Emulation.setCPUThrottlingRate', { rate: 4 });
  if (process.argv[3]) await p.addInitScript(() => Object.defineProperty(window, '__boot', { set() {}, get() { return undefined; } }));
  await p.addInitScript(() => { new MutationObserver((_, o) => { if (document.querySelector('#list .thread-row')) { window.__firstRow = performance.now(); o.disconnect(); } }).observe(document, { childList: true, subtree: true }); });
  await p.goto('http://127.0.0.1:8099/' + (process.argv[2] ?? '')); await p.waitForSelector('#list .thread-row'); await p.waitForTimeout(500);
  console.log(JSON.stringify(await p.evaluate(() => ({ first: Math.round(window.__firstRow), marks: performance.getEntriesByType('mark').map(m => m.name + ':' + Math.round(m.startTime)).join(' '), boot: !!window.__boot, res: performance.getEntriesByType('resource').filter(e => !/svg|png|events/.test(e.name)).slice(0, 8).map(e => [e.name.slice(22, 50), Math.round(e.startTime), Math.round(e.responseEnd)]), dcl: Math.round(performance.getEntriesByType('navigation')[0].domContentLoadedEventEnd) }))));
  await ctx.close();
}
await b.close();
