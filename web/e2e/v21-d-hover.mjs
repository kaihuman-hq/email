// v21 WP-D screen: hover actions cloned from the shell template (light + dark), mock demo.
//   node web/e2e/v21-d-hover.mjs [base]
import { chromium } from 'playwright';
const base = process.argv[2] ?? 'http://127.0.0.1:8097';
const b = await chromium.launch();
for (const scheme of ['light', 'dark']) {
  const p = await (await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2, colorScheme: scheme })).newPage();
  await p.goto(base + '/#needs-answer');
  await p.waitForSelector('#list .thread-row');
  await p.locator('#threads > li:not(.stack) > .thread-row:not(:has(.row-actions))').nth(1).hover();
  await p.waitForSelector('#list .thread-row:hover > .row-actions');
  await p.screenshot({ path: `docs/design/v21/d-hover-actions${scheme === 'dark' ? '-dark' : ''}.png` });
}
await b.close();
