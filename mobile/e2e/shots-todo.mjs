// To do card on top of the Mail list -> docs/design/mobile/todo/, light + dark, 390x844 at
// deviceScaleFactor 2: Mail (Needs answer) with the card, the card folded, Feed with the card.
//
//   DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist <demo>      # :8099
//   node mobile/e2e/shots-todo.mjs http://127.0.0.1:8099/m/
//
// Read-only: nothing is changed on the demo.
import { mkdirSync } from 'node:fs';
import { launch, pairMock, url } from './lib.mjs';

const OUT = new URL('../../docs/design/mobile/todo/', import.meta.url).pathname;
mkdirSync(OUT, { recursive: true });
const W = 390;
const settle = (page, ms = 1400) => page.waitForTimeout(ms);
const snap = async (page, name) => { await page.screenshot({ path: `${OUT}${name}.png` }); console.log('shot', name); };

async function run(scheme) {
  const sfx = scheme === 'dark' ? '-dark' : '';
  const { browser, page } = await launch(scheme, { viewport: { width: W, height: 844 }, screen: { width: W, height: 844 }, deviceScaleFactor: 2 });
  await pairMock(page);
  await page.goto(url('list?view=needs-answer'));
  await page.getByTestId('todo-section').first().waitFor({ timeout: 20000 }); await settle(page, 1200);
  await snap(page, `a-mail-todo${sfx}`);
  const title = page.getByTestId('todo-section').first().getByRole('button', { name: /^To do/ }).first();
  await title.click(); await settle(page, 600);
  await snap(page, `b-mail-todo-folded${sfx}`);
  await title.click(); await settle(page, 400);
  await page.getByTestId('view-pill-feed').first().click(); await settle(page, 1500);
  await snap(page, `c-feed-todo${sfx}`);
  await page.getByTestId('view-pill-needs-answer').first().click(); await settle(page, 600);
  await browser.close();
}

await run('light');
await run('dark');
