// mobile5 screenshots (left drawer menu, big screen titles, Sent list, brand logos, dev refs and
// chips in rows, stack row, thread header with logo) -> docs/design/mobile/v5/, light + dark,
// 390x844 at deviceScaleFactor 2.
//
//   DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist <demo>      # :8099
//   node mobile/e2e/shots-v5.mjs http://127.0.0.1:8099/m/
//
// Read-only: nothing is changed on the demo.
import { mkdirSync } from 'node:fs';
import { launch, pairMock, url } from './lib.mjs';

const OUT = new URL('../../docs/design/mobile/v5/', import.meta.url).pathname;
mkdirSync(OUT, { recursive: true });
const W = 390;
const settle = (page, ms = 1400) => page.waitForTimeout(ms);
const snap = async (page, name) => { await page.screenshot({ path: `${OUT}${name}.png` }); console.log('shot', name); };

async function openDrawer(page, midSlide = false) {
  await page.getByRole('button', { name: 'More', exact: true }).first().click();
  // the drawer slides in over 260 ms (More.tsx OPEN_MS); ~110 ms in is about half way
  await page.waitForTimeout(midSlide ? 110 : 900);
}

async function scrollDown(page, n = 4) {
  await page.mouse.move(W / 2, 500);
  for (let i = 0; i < n; i++) { await page.mouse.wheel(0, 150); await page.waitForTimeout(80); }
  await settle(page, 900);
}

async function run(scheme) {
  const sfx = scheme === 'dark' ? '-dark' : '';
  const { browser, page } = await launch(scheme, { viewport: { width: W, height: 844 }, screen: { width: W, height: 844 }, deviceScaleFactor: 2 });
  await pairMock(page);

  // (a) drawer open from Mail; (b) mid-slide; (c) drawer scrolled to its foot
  await page.goto(url('list')); await settle(page, 1800);
  await openDrawer(page);
  await snap(page, `a-drawer${sfx}`);
  await page.getByRole('button', { name: 'Close menu' }).first().click();
  await settle(page, 600);
  await openDrawer(page, true);
  await snap(page, `b-drawer-slide${sfx}`);
  await settle(page, 600);
  await scrollDown(page, 6);
  await snap(page, `c-drawer-foot${sfx}`);

  // (d..h) secondary screens with big titles
  for (const [path, name] of [['settings', 'd-settings'], ['projects', 'e-projects'], ['labels', 'f-labels'], ['rules', 'g-rules'], ['outbox', 'h-outbox']]) {
    await page.goto(url(path)); await settle(page, 1800);
    await snap(page, `${name}${sfx}`);
  }

  // (i) Sent list: recipients named, first recipient's tile
  await page.goto(url('list?view=sent')); await settle(page, 1800);
  await snap(page, `i-sent${sfx}`);

  // (j) Mail list (Needs answer): brand logos; (k) Feed: GitHub / npm / crates rows with refs + chips
  await page.goto(url('list')); await settle(page, 1800);
  await snap(page, `j-mail${sfx}`);
  await page.goto(url('list?view=feed')); await settle(page, 1800);
  await snap(page, `k-feed-dev${sfx}`);
  await scrollDown(page, 4);
  await snap(page, `l-feed-dev-more${sfx}`);

  // (m) the GitHub stack (acme/api) in Needs answer: member rows with refs + status chips
  await page.goto(url('list?view=needs-answer')); await settle(page, 1800);
  await page.locator('[aria-label^="Stack acme/api"]').first().click();
  await settle(page, 1800);
  await snap(page, `m-stack${sfx}`);

  // (n) a GitHub thread: header with the brand logo
  await page.getByText('Add retry budget to HTTP client').filter({ visible: true }).first().click();
  await settle(page, 2200);
  await snap(page, `n-thread${sfx}`);

  // (o) crates.io rows (Rust mark) further down Needs answer
  await page.goto(url('list?view=needs-answer')); await settle(page, 1800);
  await page.mouse.move(W / 2, 500);
  // scroll until a crates.io row sits in the upper part of the screen (isVisible ignores the viewport)
  const crates = page.getByText(/acme-(core|macros)@/).filter({ visible: true }).first();
  for (let i = 0; i < 80; i++) {
    const b = await crates.boundingBox().catch(() => null);
    if (b && b.y > 150 && b.y < 420) break;
    await page.mouse.wheel(0, b && b.y < 150 ? -120 : 200); await page.waitForTimeout(120);
  }
  await settle(page, 900);
  await snap(page, `o-mail-crates${sfx}`);

  await browser.close();
}

await run('light');
await run('dark');
