// WP-C screens: node web/e2e/v21-c-shots.mjs (demo mock on :8099)
import { chromium } from 'playwright';
const B = process.env.BASE || 'http://127.0.0.1:8099';
const out = process.env.OUT || '../docs/design/v21';
const br = await chromium.launch();
for (const scheme of ['light', 'dark']) {
  const ctx = await br.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: scheme });
  const p = await ctx.newPage();
  const shot = async (n) => p.screenshot({ path: `${out}/${n}-${scheme}.png` });
  const search = async (q) => { await p.goto(`${B}/#search?q=${encodeURIComponent(q)}`); await p.waitForSelector('#threads', { timeout: 8000 }); await p.waitForTimeout(500); };
  await search('invoice');
  await shot('c-best');
  await search('launch review');
  await shot('c-looser');
  await p.goto(B + '/'); await p.waitForTimeout(800);
  await p.keyboard.press('/'); await p.waitForTimeout(800);
  await shot('c-recent');
  await search('müller');
  await p.click('button.gmail-search').catch(() => {});
  await p.waitForTimeout(1500);
  await shot('c-gmail');
  await ctx.close();
}
await br.close();
