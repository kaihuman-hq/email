// Message frames grow to their content: no inner vertical scrollbar, wheel over a frame scrolls
// the thread body. Fresh mock demo (thread 6200 = modern newsletter, 339 = long newsletter):
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/frame-scroll.mjs [base] [--shots=dir] [--tag=before|after]
// Remote images are served by a route with a delay (late images grow the document after load).
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const shots = process.argv.find((a) => a.startsWith('--shots='))?.slice(8);
const tag = process.argv.find((a) => a.startsWith('--tag='))?.slice(6) ?? 'after';
// Real scrollbars (Playwright hides them in headless): a 1px overflow must not show one.
const b = await chromium.launch({ ignoreDefaultArgs: ['--hide-scrollbars'] });
const fail = [];
const check = (name, ok, info = '') => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${name} ${info}`); if (!ok) fail.push(name); };
// 1x1 png scaled by width/height attributes; a 640x900 "image" via an SVG keeps it tall.
const svg = (w, h) => `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}"><rect width="100%" height="100%" fill="#444"/></svg>`;

async function page(viewport, dark) {
  const ctx = await b.newContext({ viewport, deviceScaleFactor: 1, colorScheme: dark ? 'dark' : 'light' });
  await ctx.route(/^https:\/\/(img\.streamly|cdn)\.example/, async (r) => {
    await new Promise((res) => setTimeout(res, 600));
    const tall = /hero|banner/.test(r.request().url());
    await r.fulfill({ contentType: 'image/svg+xml', body: svg(640, tall ? 900 : 360) });
  });
  const p = await ctx.newPage();
  return { ctx, p };
}

/** Inner metrics of every frame in `scope`: document scrollHeight vs. its visible height. */
const frames = (p, scope) => p.evaluate((sel) => [...document.querySelectorAll(`${sel} iframe`)].map((f) => {
  const d = f.contentDocument?.documentElement;
  return { h: f.clientHeight, sh: d?.scrollHeight ?? -1, ch: d?.clientHeight ?? -1, sw: d?.scrollWidth ?? -1, cw: d?.clientWidth ?? -1 };
}), scope);
const innerScroll = (m) => m.sh > m.ch;

async function open(p, id, hash = '#feed') {
  if (!p.url().startsWith(base)) {
    await p.goto(`${base}/${hash}`);
    await p.waitForSelector('#list .thread-row');
    await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  }
  await p.evaluate((i) => window.htmx.ajax('get', `/threads/${i}`, '#pane'), String(id));
  await p.waitForSelector(`#pane article[data-thrid="${id}"] iframe`);
  await p.waitForTimeout(500);
}

async function loadImages(p) {
  const btn = p.locator('#pane .load-images').first();
  if (await btn.count()) await btn.click();
  await p.waitForTimeout(1600); // route delay + image decode + re-measure
}

async function wheelOverFrame(p) {
  const sc = p.locator('#pane .thread-body');
  const before = await sc.evaluate((e) => e.scrollTop);
  const box = await p.locator('#pane iframe').first().boundingBox();
  await p.mouse.move(box.x + box.width / 2, Math.min(box.y + 200, box.y + box.height - 10));
  for (let i = 0; i < 4; i++) { await p.mouse.wheel(0, 300); await p.waitForTimeout(120); }
  await p.waitForTimeout(300);
  return { before, after: await sc.evaluate((e) => e.scrollTop) };
}

for (const [label, viewport] of [['wide', { width: 1400, height: 900 }], ['narrow', { width: 1000, height: 800 }]]) {
  const { ctx, p } = await page(viewport, true);
  await open(p, 6200);
  await loadImages(p);
  const m = await frames(p, '#pane');
  check(`${label} 6200: no inner vertical scroll`, m.length > 0 && !m.some(innerScroll), JSON.stringify(m));
  if (shots) await p.screenshot({ path: `${shots}/frame-scroll-${tag}-${label}.png` });
  const w = await wheelOverFrame(p);
  check(`${label} 6200: wheel over frame scrolls .thread-body`, w.after > w.before + 200, JSON.stringify(w));
  await open(p, 339);
  await loadImages(p);
  const m2 = await frames(p, '#pane');
  check(`${label} 339: no inner vertical scroll`, m2.length > 0 && !m2.some(innerScroll), JSON.stringify(m2));
  await ctx.close();
}

// The window getting narrower after load (wide table now overflows: horizontal scrollbar).
{
  const { ctx, p } = await page({ width: 1400, height: 900 }, false);
  await open(p, 6200);
  await loadImages(p);
  await p.setViewportSize({ width: 1150, height: 900 });
  await p.waitForTimeout(800);
  const m = await frames(p, '#pane');
  check('resize: no inner vertical scroll', m.length > 0 && !m.some(innerScroll), JSON.stringify(m));
  await ctx.close();
}

// Quick preview (`v`) on the newsletter row.
{
  const { ctx, p } = await page({ width: 1400, height: 900 }, false);
  await ctx.addInitScript(() => localStorage.setItem('preview', '1'));
  await p.goto(`${base}/#feed`);
  await p.waitForSelector('#list .thread-row');
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await p.waitForTimeout(1200); // the selected row's own preview lands first
  await p.evaluate(() => window.htmx.ajax('get', '/threads/6200?preview=1', '#preview'));
  await p.waitForSelector('#preview [data-thrid="6200"] iframe, #preview iframe[data-sender^="info@mailer.streamly"]', { state: 'attached' });
  await p.waitForTimeout(2200);
  const m = await frames(p, '#preview');
  check('preview: no inner vertical scroll', m.length > 0 && !m.some(innerScroll), JSON.stringify(m));
  if (shots) await p.screenshot({ path: `${shots}/frame-scroll-${tag}-preview.png` });
  await ctx.close();
}

await b.close();
console.log(fail.length ? `FAILED: ${fail.join(', ')}` : 'all passed');
process.exit(fail.length ? 1 : 0);
