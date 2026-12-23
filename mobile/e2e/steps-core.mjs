// Core flow (WP-0 + mobile v1): Pair / demo -> Today -> direct loads close to Today -> list swipe
// Done + Undo -> thread -> Later -> reply -> Send -> Undo (core); Screener deck -> Clear -> Zero
// (coreEnd, destructive: run it last); leave the demo (leaveDemo, own browser).
import { launch, pairMock, url, drag, toZero, BASE } from './lib.mjs';

/** WP-0 B1: a screen loaded directly (reload, deep link) closes to Today, not nowhere. */
async function closesToToday(page, path, close) {
  await page.goto(url(path));
  await page.waitForTimeout(1200);
  const btn = close(page).first();
  if (!(await btn.waitFor({ state: 'visible', timeout: 6000 }).then(() => true, () => false))) return false;
  await btn.click();
  return page.waitForURL(/\/today/, { timeout: 6000 }).then(() => true, () => false);
}

/** Server: pair with the mock demo; demo: "Try the demo" (?demo=1). */
export async function start(page, demo) {
  if (!demo) return pairMock(page);
  await page.goto(url('', '&demo=1'));
  await page.waitForURL(/\/today/, { timeout: 10000 });
  await page.waitForTimeout(800);
}

export async function core({ page, check, seen, gone, D, demo }) {
  // 1 Pair -> Today
  await start(page, demo);
  check('start lands on Today', /\/today/.test(page.url()));
  check('Today shows a card', await seen(page.getByText('Needs you', { exact: true })));
  check('More on Today (top action space)', await seen(page.getByRole('button', { name: 'More', exact: true })));
  check('tab bar has Mail, Today is selected', await seen(page.getByTestId('tab-mail'))
    && await page.getByTestId('tab-today').first().getAttribute('aria-selected') === 'true');

  // 1a dock search field: a tap opens Search, its dock field is the live input
  await page.getByTestId('dock-search').first().click();
  check('dock field opens Search', await page.waitForURL(/\/search/, { timeout: 8000 }).then(() => true, () => false));
  await page.waitForTimeout(400);
  await page.keyboard.type('re', { delay: 40 });
  check('Search keeps the query in the dock field', await page.waitForFunction(() =>
    [...document.querySelectorAll('[data-testid=dock-search]')].some((e) => e.offsetParent && e.value === 're'), null, { timeout: 5000 }).then(() => true, () => false));
  await page.getByRole('button', { name: 'Close search' }).first().click();
  await page.waitForURL(/\/today/, { timeout: 8000 }).catch(() => {});

  // 1b WP-0 B1: direct loads, Close -> Today
  check('direct /search, Close -> Today', await closesToToday(page, 'search', (p) => p.getByRole('button', { name: 'Close search' })));
  check('direct /compose, Cancel -> Today', await closesToToday(page, 'compose', (p) => p.getByLabel(/Cancel/)));
  check('direct /clear, Close -> Today', await closesToToday(page, 'clear', (p) => p.getByRole('button', { name: 'Close', exact: true })));
  check('direct /screener, Close -> Today', await closesToToday(page, 'screener', (p) => p.getByRole('button', { name: 'Close', exact: true })));
  await page.goto(url('today'));
  await seen(page.getByText('Needs you', { exact: true }));

  // 2 list, swipe Done, undo
  await page.getByTestId('tab-mail').first().click();
  const row = page.getByText(D.swipe).first();
  check('list shows rows', await seen(row));
  check('More and Select on List', await seen(page.getByRole('button', { name: 'More', exact: true }))
    && await seen(page.getByRole('button', { name: 'Select', exact: true })));
  check('tab bar on Mail has Today', await seen(page.getByTestId('tab-today')));
  // view strip (pills under the title): tap switches, the active pill is selected
  const pill = (v) => page.getByTestId(`view-pill-${v}`).first();
  check('view strip on Mail', await seen(pill('waiting')));
  await pill('waiting').click();
  check('pill switches to Waiting', await seen(page.getByLabel(/^Waiting, choose another view/)));
  check('active pill is selected', (await pill('waiting').getAttribute('aria-selected')) === 'true');
  check('active pill shows its name, inactive pills an icon only',
    (await pill('waiting').innerText()).includes('Waiting') && !(await pill('feed').innerText()).includes('Feed'));
  check('icon pill keeps its name for screen readers', /^Feed/.test((await pill('feed').getAttribute('aria-label')) ?? ''));
  await pill('needs-answer').click();
  check('pill switches back', await seen(page.getByLabel(/^Needs answer, choose another view/)));
  // The To do card sits above the rows: bring the row into view (clear of the dock) first.
  await row.evaluate((e) => e.scrollIntoView({ block: 'center' }));
  await page.waitForTimeout(300);
  const b = await row.boundingBox();
  await drag(page, 40, b.y + 10, 360);
  check('swipe right takes the row away', await gone(page.getByText(D.swipe)));
  const undo = page.getByText('Undo', { exact: true });
  check('Done pill has Undo', await seen(undo.last()));
  check('exactly one pill after an action', (await undo.count()) === 1);
  await undo.last().click();
  check('Undo puts the row back', await seen(page.getByText(D.swipe)));

  // 3 thread -> Later sheet
  await page.getByText(D.open).first().click();
  await page.waitForURL(/thread\//);
  check('thread opens', await seen(page.getByText(D.messages)));
  await page.getByText('Later', { exact: true }).first().click();
  await page.waitForTimeout(900);
  // "Later today" is not offered late in the day: Tomorrow is always there.
  check('Later sheet opens', (await page.getByText('Tomorrow', { exact: true }).count()) > 0);
  await page.getByText('Tomorrow', { exact: true }).first().click();
  check('Later shows a pill', await seen(page.getByText(/^Until /)));
  await page.getByText('Undo', { exact: true }).last().click();

  // 4 reply -> send -> undo
  await page.getByText('Reply', { exact: true }).last().click();
  await page.waitForURL(/compose/);
  await page.getByRole('textbox', { name: 'Message' }).fill('Thanks, comments on Thursday.');
  await page.getByLabel('Send').click();
  check('Send shows "Sent" with Undo', await seen(page.getByText('Sent', { exact: true })));
  await page.getByText('Undo', { exact: true }).last().click();
  check('Undo send brings the draft back', await seen(page.getByRole('textbox', { name: 'Message' })));
  await page.getByLabel(/Cancel/).click();
  // Cancel goes back in history; a page.goto before that lands would be undone by it
  await page.waitForURL((u) => !/\/compose/.test(u.pathname), { timeout: 6000 }).catch(() => {});
  await page.waitForTimeout(500);
}

export async function coreEnd({ page, check, seen, demo, skip }) {
  // 5 Screener deck (server: 5 senders, fixture: 3)
  await page.goto(url('screener'));
  check('deck opens', await seen(page.getByText(/^1 of \d+$/)));
  for (let i = 0; i < 20; i++) {
    // the leaving card keeps a disabled "Let in": only press an enabled one
    const btn = page.getByRole('button', { name: 'Let in', exact: true, disabled: false });
    if (!(await seen(btn, 3000))) break;
    await btn.first().click({ timeout: 3000 }).catch(() => {});
    await page.waitForTimeout(500);
  }
  check('deck ends', !(await seen(page.getByText(/^\d+ of \d+$/), 1500)));

  // 6 Clear -> Zero. Demo mode leaves the deck by Close (a goto would reset the fixture).
  if (demo) await page.getByRole('button', { name: 'Close', exact: true }).first().click().catch(() => {});
  else await page.goto(url('today'));
  await page.waitForURL(/\/today/, { timeout: 6000 }).catch(() => {});
  await page.getByText('Clear', { exact: true }).first().click();
  check('Clear opens', await seen(page.getByText(/left$/)));
  // Clear runs Screener -> needs you -> Needs answer (queue-core.ts). Server: other mail stays open,
  // so it ends quietly back on Today; the fixture has nothing open outside that queue: Zero.
  for (let i = 0; i < 160 && /\/clear/.test(page.url()); i++) {
    const letIn = page.getByRole('button', { name: 'Let in', exact: true });
    const done = page.getByRole('button', { name: 'Done', exact: true }).last();
    const target = (await letIn.count()) ? letIn.first() : done;
    await target.click({ timeout: 4000 }).catch(() => {});
    await page.waitForTimeout(200);
  }
  if (demo) {
    check('Clear ends on Zero (fixture: nothing else open)', /\/zero/.test(page.url()) && await seen(page.getByText('Zero.', { exact: true })));
    skip('API brings the demo to zero', 'fixture back end: Clear already reached Zero');
    return;
  }
  check('Clear ends back on Today', /\/today/.test(page.url()));
  // The rest of the open mail goes through the API; a Clear on an empty queue then ends on Zero.
  check('API brings the demo to zero', await toZero(BASE));
  await page.goto(url('today'));
  await page.getByText('Clear', { exact: true }).first().click();
  check('Clear ends on Zero', await seen(page.getByText('Zero.', { exact: true }), 10000));
}

/** WP-0 B3-B5: leave the demo (fresh browser storage), reload stays on Pair. Fixture in both modes. */
export async function leaveDemo({ check, seen }) {
  const { browser, page } = await launch('light');
  try {
    await page.goto(url('', '&demo=1'));
    await page.waitForURL(/today/, { timeout: 10000 });
    check('demo chip opens settings', await seen(page.getByRole('button', { name: 'Demo, open settings' })));
    await page.getByRole('button', { name: 'More', exact: true }).click();
    check('More lists its rows', await seen(page.getByText('Outbox & drafts', { exact: true })));
    await page.getByRole('button', { name: 'Settings', exact: true }).last().click();
    const leave = page.getByText('Leave the demo', { exact: true });
    check('More -> Settings', await seen(leave));
    await leave.click();
    check('Leave -> Pair', await page.waitForURL(/\/pair/, { timeout: 8000 }).then(() => true, () => false)
      && await seen(page.getByText('Connect to my server')));
    await page.reload();
    await page.waitForTimeout(1500);
    check('reload stays on Pair', !/today/.test(page.url()) && await seen(page.getByText('Connect to my server')));
  } finally {
    await browser.close();
  }
}
