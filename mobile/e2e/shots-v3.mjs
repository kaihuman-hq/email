// mobile3 screenshots (view pill strip, unread dots, multi-select, two-tier left swipe, thread Delete)
// -> docs/design/mobile/v3/, light + dark, 390x844 at deviceScaleFactor 2.
//
//   DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist <demo>      # :8099
//   node mobile/e2e/shots-v3.mjs http://127.0.0.1:8099/m/
//
// Nothing is committed on the demo: swipes are shot mid-gesture and slid back, selection is cancelled.
import { mkdirSync } from 'node:fs';
import { launch, pairMock, url, drag, cancelTo } from './lib.mjs';

const OUT = new URL('../../docs/design/mobile/v3/', import.meta.url).pathname;
mkdirSync(OUT, { recursive: true });
const W = 390;
const settle = (page, ms = 1400) => page.waitForTimeout(ms);
const snap = async (page, name) => { await page.screenshot({ path: `${OUT}${name}.png` }); console.log('shot', name); };

async function mail(page) {
  await page.goto(url('list')); await settle(page, 1800);
}

/** Hold a left swipe on the row with this text at `frac` of the width, shoot, slide back. */
async function swipeShot(page, text, frac, name) {
  const b = await page.getByText(text).first().boundingBox();
  const y = b.y + 10;
  const x0 = W - 20;
  const x1 = Math.round(x0 - frac * W);
  const s = await drag(page, x0, y, x1, true);
  await settle(page, 500);
  await snap(page, name);
  await cancelTo(page, s, y, x0, x1);
  await settle(page, 800);
}

async function run(scheme) {
  const sfx = scheme === 'dark' ? '-dark' : '';
  const { browser, page } = await launch(scheme, { viewport: { width: W, height: 844 }, screen: { width: W, height: 844 }, deviceScaleFactor: 2 });
  await pairMock(page);

  // (a) Mail list with the view pill strip and unread dots
  await mail(page);
  await snap(page, `a-list${sfx}`);

  // (b) sticky strip after scrolling
  await page.mouse.move(W / 2, 600);
  for (let i = 0; i < 6; i++) { await page.mouse.wheel(0, 200); await page.waitForTimeout(80); }
  await settle(page, 900);
  await snap(page, `b-strip-sticky${sfx}`);

  // (c) selection mode, 3 rows selected, bar with Delete
  await mail(page);
  await page.getByRole('button', { name: 'Select', exact: true }).first().click();
  const avatars = page.locator('[data-testid^="select-"]');
  for (let i = 0; i < 3; i++) await avatars.nth(i).click();
  await page.getByText('3 selected', { exact: true }).waitFor();
  await settle(page, 600);
  await snap(page, `c-select${sfx}`);
  await page.getByRole('button', { name: 'Cancel selection' }).click();
  await settle(page, 600);

  // (d) left swipe in the Later tier, (e) deeper in the red Delete tier
  await swipeShot(page, 'Deploy to staging failed', 0.42, `d-swipe-later${sfx}`);
  await swipeShot(page, 'Deploy to staging failed', 0.82, `e-swipe-delete${sfx}`);

  // (f) thread reader top bar with Delete
  await page.goto(url('thread/6000?view=done')); await settle(page, 2000);
  await snap(page, `f-thread${sfx}`);

  await browser.close();
}

await run('light');
await run('dark');
