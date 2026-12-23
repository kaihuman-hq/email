// mobile6 screenshots (glass chrome after the iOS reference: round menu button, glass pill with
// Search and the screen's action, big sans titles, soft grouped lists, compose pill over a tab bar)
// -> docs/design/mobile/v6/, light + dark, 390x844 at deviceScaleFactor 2.
//
//   DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist <demo>      # :8099
//   node mobile/e2e/shots-v6.mjs http://127.0.0.1:8099/m/
//
// Read-only: nothing is changed on the demo.
import { mkdirSync } from 'node:fs';
import { launch, pairMock, url } from './lib.mjs';

const OUT = new URL('../../docs/design/mobile/v6/', import.meta.url).pathname;
mkdirSync(OUT, { recursive: true });
const W = 390;
const settle = (page, ms = 1400) => page.waitForTimeout(ms);
const snap = async (page, name) => { await page.screenshot({ path: `${OUT}${name}.png` }); console.log('shot', name); };

async function run(scheme) {
  const sfx = scheme === 'dark' ? '-dark' : '';
  const { browser, page } = await launch(scheme, { viewport: { width: W, height: 844 }, screen: { width: W, height: 844 }, deviceScaleFactor: 2 });
  await pairMock(page);
  const shots = [
    ['today', 'a-today'], ['list?view=needs-answer', 'b-mail'], ['list?view=feed', 'c-feed'], ['projects', 'd-projects'],
    ['calendar', 'e-calendar'], ['settings', 'f-settings'], ['search?q=invoice', 'h-search'],
  ];
  for (const [path, name] of shots) {
    await page.goto(url(path)); await settle(page, 1800);
    await snap(page, `${name}${sfx}`);
  }
  await page.goto(url('thread/380')); await settle(page, 1800);
  await page.getByRole('button', { name: 'Reply', exact: true }).first().click(); await settle(page, 1800);
  await page.keyboard.type('Thanks Lena, looks good.'); await settle(page, 600);
  await snap(page, `n-compose${sfx}`);
  await page.goto(url('list?view=needs-answer')); await settle(page, 1800);
  await page.getByRole('button', { name: 'More', exact: true }).first().click();
  await settle(page, 900);
  await snap(page, `g-drawer${sfx}`);
  await page.goto(url('list?view=needs-answer')); await settle(page, 1800);
  await page.locator('[aria-label^="Stack acme/api"]').first().click();
  await settle(page, 1800);
  await page.getByText('Add retry budget to HTTP client').filter({ visible: true }).first().click();
  await settle(page, 2200);
  await snap(page, `i-thread${sfx}`);
  // attachments: the thread with chips, then the in-app viewer for a PDF, a Markdown note and an image
  for (const [id, chip, name] of [['380', 'Invoice 2026-114.pdf', 'k-att-pdf'], ['380', 'Kick-off notes.md', 'l-att-md'], ['381', 'layout-bug.png', 'm-att-image']]) {
    await page.goto(url(`thread/${id}`)); await settle(page, 2000);
    if (name === 'k-att-pdf') await snap(page, `j-att-thread${sfx}`);
    await page.locator(`[aria-label^="${chip}"]`).first().click();
    await settle(page, 2500);
    await snap(page, `${name}${sfx}`);
  }
  await browser.close();
}

await run(process.argv.includes('--dark') ? 'dark' : 'light');
if (!process.argv.includes('--dark') && !process.argv.includes('--light')) await run('dark');
