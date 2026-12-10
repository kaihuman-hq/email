// Screens of the Projects activity axis (fresh mock demo):
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/projects-axis-shots.mjs [base] [--out=docs/design/projects]
// Writes timeline-axis-{light,dark,hover,zoomed,phone}.png at deviceScaleFactor 2.
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const out = process.argv.find((a) => a.startsWith('--out='))?.slice(6) ?? 'docs/design/projects';
const b = await chromium.launch();
const errors = [];

async function open(scheme, viewport = { width: 1400, height: 900 }, mobile = false) {
  const ctx = await b.newContext({ viewport, deviceScaleFactor: 2, colorScheme: scheme, isMobile: mobile, hasTouch: mobile });
  const p = await ctx.newPage();
  p.on('pageerror', (e) => errors.push(String(e)));
  await p.goto(`${base}/#projects?p=Acme%20relaunch`);
  await p.waitForSelector('#projects .proj-tl .tl-dot', { timeout: 10_000 });
  await p.waitForTimeout(500);
  return { ctx, p };
}

const clip = async (p, extra = 0) => {
  const r = await p.locator('#projects .proj-main').boundingBox();
  return { x: r.x, y: r.y, width: r.width, height: Math.min(r.height, 260 + extra) };
};

{
  const { ctx, p } = await open('light');
  await p.screenshot({ path: `${out}/timeline-axis-light.png` });
  const dots = p.locator('#projects .tl-dot');
  const n = await dots.count();
  let big = 0;
  for (let i = 0; i < n; i++) if (+(await dots.nth(i).getAttribute('data-n')) > +(await dots.nth(big).getAttribute('data-n'))) big = i;
  await dots.nth(big).hover();
  await p.waitForTimeout(200);
  await p.screenshot({ path: `${out}/timeline-axis-hover.png`, clip: await clip(p, 40) });
  await dots.nth(big).click();
  await p.waitForTimeout(300);
  await p.locator('#projects .tl-dot').first().hover();
  await p.waitForTimeout(200);
  await p.screenshot({ path: `${out}/timeline-axis-zoomed.png`, clip: await clip(p, 40) });
  console.log('dots', n, 'zoomed dots', await p.locator('#projects .tl-dot').count(), 'h', (await p.locator('#projects .proj-tl').boundingBox()).height);
  await ctx.close();
}
{
  const { ctx, p } = await open('dark');
  await p.screenshot({ path: `${out}/timeline-axis-dark.png` });
  await ctx.close();
}
{
  const { ctx, p } = await open('light', { width: 390, height: 844 }, true);
  await p.screenshot({ path: `${out}/timeline-axis-phone.png` });
  await ctx.close();
}
await b.close();
if (errors.length) { console.log('page errors', errors); process.exit(1); }
