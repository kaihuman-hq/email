// mobile4 screenshots (dock with Today / Mail toggle + search + compose, top action space, icon-only
// view strip, More menu, Select, thread actions, widgets preview) -> docs/design/mobile/v4/,
// light + dark, 390x844 at deviceScaleFactor 2.
//
//   DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist <demo>      # :8099
//   node mobile/e2e/shots-v4.mjs http://127.0.0.1:8099/m/
//
// Nothing is committed on the demo: selection is cancelled, sheets are closed.
import { mkdirSync } from 'node:fs';
import { launch, pairMock, url, BASE } from './lib.mjs';

const OUT = new URL('../../docs/design/mobile/v4/', import.meta.url).pathname;
mkdirSync(OUT, { recursive: true });
const W = 390;
const settle = (page, ms = 1400) => page.waitForTimeout(ms);
const snap = async (page, name) => { await page.screenshot({ path: `${OUT}${name}.png` }); console.log('shot', name); };
const btn = (page, name) => page.getByRole('button', { name, exact: true });

async function scrollDown(page, n = 4) {
  await page.mouse.move(W / 2, 500);
  for (let i = 0; i < n; i++) { await page.mouse.wheel(0, 150); await page.waitForTimeout(80); }
  await settle(page, 900);
}

async function run(scheme) {
  const sfx = scheme === 'dark' ? '-dark' : '';
  const { browser, page } = await launch(scheme, { viewport: { width: W, height: 844 }, screen: { width: W, height: 844 }, deviceScaleFactor: 2 });
  await pairMock(page);

  // (a) Today: top action space (More, Select) + dock (Mail toggle, search field, compose)
  await page.goto(url('today')); await settle(page, 2000);
  await snap(page, `a-today${sfx}`);

  // (b) Today with the top space scrolled away
  await scrollDown(page);
  await snap(page, `b-today-scrolled${sfx}`);

  // (c) Mail list via the dock toggle: icon-only strip, labelled active pill
  await page.goto(url('today')); await settle(page, 1600);
  await page.getByTestId('dock-toggle').first().click();
  await settle(page, 1800);
  await snap(page, `c-mail${sfx}`);

  // (d) Mail with the top space scrolled away
  await scrollDown(page, 3);
  await snap(page, `d-mail-scrolled${sfx}`);

  // (e) More menu (Settings included)
  await page.goto(url('list')); await settle(page, 1800);
  await btn(page, 'More').first().click();
  await settle(page, 900);
  await snap(page, `e-more${sfx}`);
  await page.keyboard.press('Escape');
  await settle(page, 600);

  // (f) Select mode from the top Select button
  await page.goto(url('list')); await settle(page, 1800);
  await btn(page, 'Select').first().click();
  const avatars = page.locator('[data-testid^="select-"]');
  for (let i = 0; i < 2; i++) await avatars.nth(i).click();
  await settle(page, 700);
  await snap(page, `f-select${sfx}`);
  await page.getByRole('button', { name: 'Cancel selection' }).click();
  await settle(page, 500);

  // (g) dock search: typing in the dock field -> search results
  await page.goto(url('today')); await settle(page, 1600);
  await page.getByTestId('dock-search').first().click();
  await page.waitForURL(/\/search/);
  await settle(page, 500);
  await page.keyboard.type('invoice', { delay: 60 });
  await settle(page, 2200);
  await snap(page, `g-search${sfx}`);

  // (h) thread detail with back / delete / more actions; (i) actions scrolled away
  await page.goto(url('thread/6000?view=done')); await settle(page, 2200);
  await snap(page, `h-thread${sfx}`);
  await page.getByText('Show', { exact: true }).first().click();
  await settle(page, 800);
  await scrollDown(page, 4);
  await snap(page, `i-thread-scrolled${sfx}`);

  await browser.close();
}

/** Widgets preview: each column (light, dark) as its own shot, plus ?empty=1. */
async function widgets() {
  const { browser, page } = await launch('light', { viewport: { width: 820, height: 2400 }, screen: { width: 820, height: 2400 }, deviceScaleFactor: 2, isMobile: false, hasTouch: false });
  await pairMock(page);
  // no ?frame=1: the phone frame would draw a status bar over the columns
  for (const [q, name] of [['', 'w-widgets'], ['?empty=1', 'w-widgets-empty']]) {
    await page.goto(`${BASE}widgets-preview${q}`); await settle(page, 1800);
    for (const col of ['light', 'dark']) {
      await page.getByTestId(`widgets-${col}`).screenshot({ path: `${OUT}${name}-${col}.png` });
      console.log('shot', `${name}-${col}`);
    }
  }
  await browser.close();
}

await run('light');
await run('dark');
await widgets();
