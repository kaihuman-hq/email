// Inbox zero (zero plan WP-M): Today's Sweep card opens the deck, the one-time setup card, a batch
// acts with Undo (the card comes back), the options sheet (alternative + "+ rule"), Skip, the deck
// ends; a suggestion on the undo pill saves a rule; suggested rules on the Rules screen; Settings rows.
import { url } from './lib.mjs';

const MAX_BATCHES = 40;

export async function zero({ page, check, skip, seen, D }) {
  await page.goto(url('today'));
  const card = page.getByTestId('today-sweep').first();
  check('Today has a Sweep card', await seen(card, 10000));
  await card.click();
  check('Sweep card opens the Sweep', await page.waitForURL(/\/sweep/, { timeout: 6000 }).then(() => true, () => false));

  const setup = page.getByTestId('sweep-setup').first();
  if (await seen(setup, 4000)) {
    check('setup card lists notice rules', await seen(page.getByTestId('sweep-setup-code')));
    await page.getByTestId('sweep-setup-ci').first().click(); // one off, the rest on
    await page.getByTestId('sweep-setup-on').first().click();
    check('setup: rules turned on', await seen(page.getByText(/^Rules on/)));
  } else skip('setup card', 'not offered');

  const top = page.getByTestId('sweep-card');
  check('deck shows a batch', await seen(top.first()));
  check('headline counts batches', await seen(page.getByTestId('sweep-headline')));
  const title = async () => (await top.first().getAttribute('aria-label').catch(() => null)) ?? (await top.first().innerText());
  const t0 = await title();

  await page.getByTestId('sweep-act').first().click();
  await page.waitForTimeout(700);
  check('suggested action takes the batch', (await title()) !== t0);
  const undo = page.getByText('Undo', { exact: true });
  check('batch has Undo', await seen(undo.last()));
  await undo.last().click();
  await page.waitForTimeout(900);
  check('Undo puts the batch back on top', (await title()) === t0);

  await page.getByTestId('sweep-options').first().click();
  const alt = page.locator('[data-testid^=sweep-alt-]');
  check('options sheet lists alternatives', await seen(alt.nth(1)));
  const t1 = await title();
  await alt.nth(1).click();
  await page.waitForTimeout(800);
  check('an alternative takes the batch', (await title().catch(() => '')) !== t1);

  const t2 = await title().catch(() => '');
  await page.getByTestId('sweep-skip').first().click();
  await page.waitForTimeout(800);
  check('Skip moves on', (await title().catch(() => '')) !== t2);

  // "+ rule": the first batch with a rule (Stripe in the fixture); its sheet switches the rule off.
  for (let i = 0; i < 6; i++) {
    await page.getByTestId('sweep-options').first().click();
    const ruleToggle = page.getByTestId('sweep-rule-toggle').first();
    if (await seen(ruleToggle, 1500)) {
      await ruleToggle.click();
      check('"+ rule" switches off', await seen(page.getByText('No rule this time'), 3000) || (await ruleToggle.getAttribute('aria-checked')) === 'false');
      await page.locator('[data-testid^=sweep-alt-]').first().click();
      await page.waitForTimeout(700);
      break;
    }
    await page.locator('[data-testid^=sweep-alt-]').first().click();
    await page.waitForTimeout(700);
    if (i === 5) skip('"+ rule" toggle', 'no batch with a rule');
  }

  for (let i = 0; i < MAX_BATCHES && (await page.getByTestId('sweep-act').count()); i++) {
    await page.getByTestId('sweep-act').first().click({ timeout: 3000 }).catch(() => {});
    await page.waitForTimeout(450);
  }
  check('the deck ends', await seen(page.getByTestId('sweep-end'), 6000) || /\/zero/.test(page.url()));

  // A suggestion on the undo pill (fixture: first Done of a machine sender; server: D.zero.suggest).
  const sug = D.zero?.suggest;
  if (sug) {
    await page.goto(url(`thread/${sug.thread}`, `&view=${sug.view}`));
    await page.getByRole('button', { name: sug.verb, exact: true }).last().click();
    const pill = page.getByTestId('pill-suggest').first();
    check('the action offers a rule', await seen(pill));
    await pill.getByRole('button', { name: /^Yes/ }).first().click();
    check('Yes saves the rule', await seen(page.getByText(/^Rule saved/)));
  } else skip('suggestion on the pill', 'no seeded case for this back end');

  await page.goto(url('rules'));
  const head = page.getByTestId('rule-suggestions').first();
  if (await seen(head, 6000)) {
    const notNow = page.getByTestId('rule-suggestions').getByRole('button', { name: 'Not now' });
    const n = await notNow.count();
    await notNow.first().click();
    await page.waitForTimeout(1000);
    check('Not now drops a suggested rule', (await notNow.count()) === n - 1);
  } else check('Rules screen lists suggested rules', !D.zero?.rules);

  await page.goto(url('settings'));
  check('Settings has Inbox zero rows', await seen(page.getByText('Daily Sweep reminder').first()));
  await page.getByText('Unread Feed to Done').first().click();
  await page.getByText('After 14 days', { exact: true }).last().click();
  check('Feed expiry saved', await seen(page.getByText('After 14 days').first()));

  // F5: the Screener card names the suggested destination.
  if (D.zero?.screenerSuggest) {
    await page.goto(url('screener'));
    check('Screener card shows the suggestion', await seen(page.getByTestId('deck-suggest'), 6000));
  } else skip('Screener suggestion', 'no machine sender in this back end');
}
