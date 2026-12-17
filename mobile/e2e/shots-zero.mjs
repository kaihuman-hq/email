// Inbox zero (zero plan WP-M) -> docs/design/mobile/zero/, light + dark, 390x844 at deviceScaleFactor 2:
// Today with the Sweep card, the setup card, the deck, the options sheet, the undo pill with a rule
// suggestion, the end card, suggested rules on Rules, Settings rows, the Screener suggestion.
//
//   node mobile/e2e/shots-zero.mjs <base>/m/ [--demo] [--scheme=light|dark]   # --demo = fixture back end, else a FRESH mock demo per scheme
//
// Changes the data it runs on (acts on batches): restart the mock demo afterwards.
import { mkdirSync } from 'node:fs';
import { launch, url } from './lib.mjs';
import { start } from './steps-core.mjs';

const demo = process.argv.includes('--demo');
const OUT = new URL('../../docs/design/mobile/zero/', import.meta.url).pathname;
mkdirSync(OUT, { recursive: true });
const W = 390;
const settle = (page, ms = 1200) => page.waitForTimeout(ms);
const snap = async (page, name) => { await page.screenshot({ path: `${OUT}${name}.png` }); console.log('shot', name); };

async function run(scheme) {
  const sfx = scheme === 'dark' ? '-dark' : '';
  const { browser, page } = await launch(scheme, { viewport: { width: W, height: 844 }, screen: { width: W, height: 844 }, deviceScaleFactor: 2 });
  await start(page, demo);
  await page.goto(url('today'));
  await page.getByTestId('today-sweep').first().waitFor({ timeout: 20000 }); await settle(page);
  await snap(page, `a-today-sweep${sfx}`);
  await page.getByTestId('today-sweep').first().click();
  const setup = page.getByTestId('sweep-setup').first();
  if (await setup.waitFor({ timeout: 5000 }).then(() => true, () => false)) {
    await settle(page, 600);
    await snap(page, `b-setup${sfx}`);
    await page.getByTestId('sweep-setup-later').first().click();
  }
  await page.getByTestId('sweep-card').first().waitFor({ timeout: 10000 }); await settle(page);
  await snap(page, `c-deck${sfx}`);
  // the first batch with a rule: earlier ones take their suggestion, then its sheet is shot
  for (let i = 0; i < 5; i++) {
    await page.getByTestId('sweep-options').first().click(); await settle(page, 700);
    if (await page.getByTestId('sweep-rule-toggle').count()) break;
    await page.locator('[data-testid^=sweep-alt-]').first().click(); await settle(page, 800);
  }
  await snap(page, `d-sheet${sfx}`);
  await page.locator('[data-testid^=sweep-alt-]').first().click(); await settle(page, 500);
  await snap(page, `e-undo-pill${sfx}`);
  for (let i = 0; i < 40 && (await page.getByTestId('sweep-act').count()); i++) {
    await page.getByTestId('sweep-act').first().click({ timeout: 3000 }).catch(() => {}); await settle(page, 450);
  }
  await page.getByTestId('sweep-end').first().waitFor({ timeout: 8000 }).catch(() => {}); await settle(page, 2400);
  await snap(page, `f-end${sfx}`);
  { // server back end: demo thread 9941 (zero_sweep.rs) crosses the Records bar on Done
    const [id, view] = demo ? ['2001', 'feed'] : ['9941', 'needs-answer'];
    await page.goto(url(`thread/${id}`, `&view=${view}`)); await settle(page);
    await page.getByRole('button', { name: 'Done', exact: true }).last().click();
    await page.getByTestId('pill-suggest').first().waitFor({ timeout: 6000 }).catch(() => {}); await settle(page, 500);
    await snap(page, `g-pill-suggest${sfx}`);
  }
  await page.goto(url('rules'));
  await page.getByTestId('rule-suggestions').first().waitFor({ timeout: 8000 }).catch(() => {}); await settle(page);
  await snap(page, `h-rules-suggest${sfx}`);
  await page.goto(url('settings'));
  await page.getByText('Daily Sweep reminder').first().scrollIntoViewIfNeeded(); await settle(page, 600);
  await snap(page, `i-settings${sfx}`);
  await page.goto(url('screener'));
  await page.getByTestId('deck-suggest').first().waitFor({ timeout: 6000 }).catch(() => {}); await settle(page);
  await snap(page, `j-screener-suggest${sfx}`);
  await browser.close();
}

// The server back end changes with each run: give one scheme per fresh demo (--scheme=dark).
const only = process.argv.find((a) => a.startsWith('--scheme='))?.slice(9);
for (const scheme of ['light', 'dark']) if (!only || only === scheme) await run(scheme);
