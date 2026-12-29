// Repeat start (service worker in place): the first list and the sidebar come from the copy on the
// device (`sw.js` `boot`, header `X-Boot` from theme-init.js), so the rows are on screen before the
// server answers; the server's answer then morphs in (`main.ts`, `boot.copy`). (The server's shell
// usually carries the sidebar already; its copy is used only when it does not.)
// Needs a fresh mock demo.   node web/e2e/boot-copy.mjs [base] [latency ms = 300]
import { chromium } from 'playwright';
import assert from 'node:assert/strict';

const base = process.argv[2] ?? 'http://127.0.0.1:8097';
const latency = Number(process.argv[3] ?? 300);
const b = await chromium.launch();
const ctx = await b.newContext({ viewport: { width: 1440, height: 900 } });
let p = await ctx.newPage();
await p.goto(base + '/');
await p.waitForSelector('#list .thread-row');
await p.waitForTimeout(1500);
await p.reload(); // the first visit is not controlled by the worker
await p.waitForSelector('#list .thread-row');
await p.waitForTimeout(2500);
assert.ok(await p.evaluate(() => !!navigator.serviceWorker.controller), 'worker in charge');
await p.close();

p = await ctx.newPage();
const cdp = await ctx.newCDPSession(p);
await cdp.send('Network.emulateNetworkConditions', { offline: false, latency, downloadThroughput: 2.5e6, uploadThroughput: 1e6 });
await p.addInitScript(() => {
  new MutationObserver((_, o) => {
    if (document.querySelector('#list .thread-row')) { o.disconnect(); window.__firstRow = performance.now(); }
  }).observe(document, { childList: true, subtree: true });
});
await p.goto(base + '/');
await p.waitForFunction(() => window.__firstRow);
const t = await p.waitForFunction(() => {
  const net = performance.getEntriesByType('resource').filter((r) => /\/containers\/needs-answer/.test(r.name));
  const boot = net.find((r) => r.initiatorType === 'fetch');
  const fresh = net.find((r) => r.initiatorType !== 'fetch' && r.responseEnd > 0);
  return boot && fresh && { first: window.__firstRow, boot: boot.responseEnd, fresh: fresh.responseEnd };
}, null, { timeout: 15_000 }).then((h) => h.jsonValue());
console.log(JSON.stringify(Object.fromEntries(Object.entries(t).map(([k, v]) => [k, Math.round(v)]))));
assert.ok(t.first < t.fresh, 'rows from the device before the server answered');
await p.waitForTimeout(1000);
assert.ok(await p.locator('#list .thread-row').count() > 0, 'rows after the answer morphed in');
console.log(`boot-copy: rows ${Math.round(t.fresh - t.first)} ms before the server answer (${latency} ms link): ok`);
await b.close();
