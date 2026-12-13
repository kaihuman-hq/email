// End-to-end flow of the web export against a FRESH mock demo (it changes the demo's data):
// Pair -> Today -> list -> swipe Done -> Undo -> thread -> Later sheet -> reply -> Send -> Undo
// -> Screener deck -> Clear -> Zero. Exit code 1 on a miss.
//
//   (cd mobile && pnpm install && npx expo export --platform web)
//   DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist <demo binary built with
//     cargo build --release -p email-server --example demo>
//   node mobile/e2e/flow.mjs http://127.0.0.1:8099/m/
import { launch, pairMock, url, drag, toZero, BASE } from './lib.mjs';

let failed = 0;
const check = (name, ok) => { console.log(ok ? 'ok  ' : 'FAIL', name); if (!ok) failed++; };
const seen = async (loc, ms = 6000) => loc.first().waitFor({ state: 'visible', timeout: ms }).then(() => true, () => false);
const gone = async (loc, ms = 6000) => loc.first().waitFor({ state: 'detached', timeout: ms }).then(() => true, () => false);

const { browser, page } = await launch('light');
try {
  // 1 Pair -> Today
  await pairMock(page);
  check('pair lands on Today', /\/today/.test(page.url()));
  check('Today shows a card', await seen(page.getByText('Needs you', { exact: true })));

  // 2 list, swipe Done, undo
  await page.getByText('Mail', { exact: true }).first().click();
  const row = page.getByText('Deploy to staging failed').first();
  check('list shows rows', await seen(row));
  const b = await row.boundingBox();
  await drag(page, 40, b.y + 10, 360);
  check('swipe right takes the row away', await gone(page.getByText('Deploy to staging failed')));
  const undo = page.getByText('Undo', { exact: true });
  check('Done pill has Undo', await seen(undo.last()));
  await undo.last().click();
  check('Undo puts the row back', await seen(page.getByText('Deploy to staging failed')));

  // 3 thread -> Later sheet
  await page.getByText('Contract draft v3').first().click();
  await page.waitForURL(/thread\//);
  check('thread opens', await seen(page.getByText('2 messages')));
  await page.getByText('Later', { exact: true }).first().click();
  await page.waitForTimeout(900);
  check('Later sheet opens', (await page.getByText('Later today').count()) > 0);
  await page.getByText('Tomorrow', { exact: true }).first().click();
  check('Later shows a pill', await seen(page.getByText(/^Until /)));
  await page.getByText('Undo', { exact: true }).last().click();

  // 4 reply -> send -> undo
  await page.getByText('Reply', { exact: true }).last().click();
  await page.waitForURL(/compose/);
  const body = page.getByRole('textbox', { name: 'Message' });
  await body.fill('Thanks, comments on Thursday.');
  await page.getByLabel('Send').click();
  check('Send shows "Sent" with Undo', await seen(page.getByText('Sent', { exact: true })));
  await page.getByText('Undo', { exact: true }).last().click();
  check('Undo send brings the draft back', await seen(page.getByRole('textbox', { name: 'Message' })));
  await page.getByLabel(/Cancel/).click();

  // 5 Screener deck
  await page.goto(url('screener'));
  check('deck opens', await seen(page.getByText('1 of 5')));
  for (let i = 0; i < 5; i++) {
    const btn = page.getByRole('button', { name: 'Let in', exact: true });
    if (!(await seen(btn, 3000))) break;
    await btn.click();
    await page.waitForTimeout(500);
  }
  check('deck ends', !(await seen(page.getByText(/^\d of 5$/), 1500)));

  // 6 Clear -> Zero
  await page.goto(url('today'));
  await page.getByText('Clear', { exact: true }).first().click();
  check('Clear opens', await seen(page.getByText(/left$/)));
  // Clear runs the Needs-you queue (cards, then threads); with other mail still open it ends
  // quietly back on Today (the Zero screen needs nothing open, queue-core.ts::ending).
  for (let i = 0; i < 160 && /\/clear/.test(page.url()); i++) {
    const letIn = page.getByRole('button', { name: 'Let in', exact: true });
    const done = page.getByRole('button', { name: 'Done', exact: true }).last();
    const target = (await letIn.count()) ? letIn.first() : done;
    await target.click({ timeout: 4000 }).catch(() => {});
    await page.waitForTimeout(200);
  }
  check('Clear ends back on Today', /\/today/.test(page.url()));
  // The rest of the open mail goes through the API; a Clear on an empty queue then ends on Zero.
  check('API brings the demo to zero', await toZero(BASE));
  await page.goto(url('today'));
  await page.getByText('Clear', { exact: true }).first().click();
  check('Clear ends on Zero', await seen(page.getByText('Zero.', { exact: true }), 10000));
} catch (e) {
  console.log('FAIL exception:', e.message.split('\n')[0]);
  failed++;
}
await browser.close();
console.log(failed ? `${failed} miss(es)` : 'flow passed');
process.exit(failed ? 1 : 0);
