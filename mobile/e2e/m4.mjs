// WP-M4 acceptance (docs/plans/mobile2-plan.md, WP-M4): the More screens on the demo back end
// (fixtures, no server data needed). Exit code 1 on a miss. `--shots` also writes screenshots to
// docs/design/mobile/m4-*.png (light + dark at 1.0, one at fontScale 1.3).
//
//   (cd mobile && pnpm install && npx expo export --platform web)
//   DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist <demo binary>
//   node mobile/e2e/m4.mjs http://127.0.0.1:8099/m/ [--shots]
import { launch, pairMock, url } from './lib.mjs';

const SHOTS = process.argv.includes('--shots');
const OUT = new URL('../../docs/design/mobile/', import.meta.url);
let failed = 0;
const check = (name, ok) => { console.log(ok ? 'ok  ' : 'FAIL', name); if (!ok) failed++; };
const seen = async (loc, ms = 6000) => loc.first().waitFor({ state: 'visible', timeout: ms }).then(() => true, () => false);
const gone = async (loc, ms = 6000) => loc.first().waitFor({ state: 'detached', timeout: ms }).then(() => true, () => false);
const btn = (page, name) => page.getByRole('button', { name, exact: true });

async function demo(page, q = '') {
  await page.goto(url('', `&demo=1${q}`));
  await page.waitForURL(/\/today/, { timeout: 10000 });
  await page.waitForTimeout(600);
}

async function viaMore(page, label) {
  await page.goto(url('today'));
  await btn(page, 'More').first().click();
  const esc = label.replace(/[&]/g, '\\&');
  const row = page.getByRole('button', { name: new RegExp(`^${esc}(,|$)`) });
  if (!(await seen(row.last()))) return false;
  await row.last().click(); // last: the sheet sits above Today's own gear ("Settings")
  await page.waitForTimeout(700);
  return true;
}

const ROWS = [
  ['Activity', /\/activity/], ['Projects', /\/projects/], ['Labels', /\/labels/], ['Rules', /\/rules/],
  ['Outbox & drafts', /\/outbox/], ['Calendar', /\/calendar/], ['Spam', /view=spam/], ['Trash', /view=trash/],
  ['Settings', /\/settings/],
];

const { browser, page } = await launch('light');
try {
  await demo(page);
  await btn(page, 'More').first().click();
  for (const [l] of ROWS) check(`More lists ${l}`, await seen(page.getByRole('button', { name: new RegExp(`^${l.replace('&', '\\&')}`) })));
  check('no row says coming soon', (await page.getByText('Coming soon').count()) === 0);

  // each opens and Back returns (goBack: the More sheet was on Today)
  for (const [l, re] of ROWS) {
    const ok = await viaMore(page, l);
    const at = ok && re.test(page.url());
    const back = btn(page, 'Back');
    const closed = at && (await seen(back)) && (await back.first().click().then(() => page.waitForURL(/\/today/, { timeout: 6000 })).then(() => true, () => false));
    check(`${l}: opens and Back returns to Today`, at && closed);
  }

  // Activity range chips
  await viaMore(page, 'Activity');
  const week = page.getByRole('tab', { name: '7 days' });
  await week.first().click();
  check('Activity: 7 days chip selected', (await week.first().getAttribute('aria-selected')) === 'true');
  await page.getByRole('tab', { name: '24 h' }).first().click();
  check('Activity: 24 h chip selected', (await page.getByRole('tab', { name: '24 h' }).first().getAttribute('aria-selected')) === 'true');
  check('Activity: Rules at work', await seen(page.getByText('Rules at work')));

  // Projects -> Acme -> Mail / People
  await viaMore(page, 'Projects');
  await page.getByText('Acme', { exact: true }).first().click();
  await page.waitForURL(/\/project\?/, { timeout: 6000 }).catch(() => {});
  check('Projects -> Acme', /p=Acme/.test(page.url()));
  await page.getByRole('tab', { name: 'People' }).first().click();
  check('Acme People tab lists people', await seen(page.getByText(/@/).nth(0)));
  await page.getByRole('tab', { name: 'Mail' }).first().click();
  check('Acme Mail tab selected', (await page.getByRole('tab', { name: 'Mail' }).first().getAttribute('aria-selected')) === 'true');

  // Rules: switch off, reorder, edit name, delete with confirm
  await viaMore(page, 'Rules');
  const sw = page.locator('input[aria-label="CI noise enabled"]').first(); // RN web: div[role=switch] wraps an input
  const on = () => sw.evaluate((e) => e.checked);
  const before = await on();
  await sw.evaluate((e) => e.click()); // RN web: the checkbox is an invisible input over the track
  await page.waitForTimeout(500);
  check('Rules: switch flips', (await on()) !== before);
  await btn(page, 'Reorder').first().click();
  await page.getByRole('button', { name: 'Move down, Newsletters to Feed' }).first().click();
  await page.waitForTimeout(600);
  const names = await page.getByRole('button', { name: /^Move up, / }).allInnerTexts().catch(() => []);
  const firstDown = await page.getByRole('button', { name: /^Move down, / }).first().getAttribute('aria-label');
  check('Rules: reorder moved Newsletters down', !!firstDown && !firstDown.includes('Newsletters') && names.length >= 0);
  await btn(page, 'Done').first().click();
  await page.getByRole('button', { name: 'Edit Old receipts' }).first().click();
  const nameBox = page.getByLabel('Rule name').first();
  await nameBox.fill('Old receipts (kept)');
  await btn(page, 'Save').last().click();
  check('Rules: name edited', await seen(page.getByText('Old receipts (kept)', { exact: true })));
  await page.getByRole('button', { name: 'Edit Acme threads' }).first().click();
  await btn(page, 'Delete rule').last().click();
  check('Rules: delete asks first', await seen(page.getByText('Delete for good?')));
  await btn(page, 'Delete').last().click();
  check('Rules: deleted', await gone(page.getByRole('button', { name: 'Edit Acme threads' })));

  // Outbox: discard failed, send scheduled now
  await viaMore(page, 'Outbox & drafts');
  check('Outbox: failed send listed', await seen(page.getByText('Contract draft').first()));
  await btn(page, 'Discard').first().click();
  check('Outbox: discard asks first', await seen(page.getByText('Discard this message for good?')));
  await btn(page, 'Discard').first().click();
  check('Outbox: failed send discarded', await gone(page.getByText('Contract draft', { exact: true })));
  await btn(page, 'Send now').first().click();
  check('Outbox: scheduled sent now', await gone(page.getByText('Re: Q1 plan', { exact: true })));

  // Calendar: 14 days. The demo's agenda is a dated snapshot, so this one runs paired to the mock
  // server (its /api/v1/agenda, or the home agenda before WP-S3 serves it).
  {
    const s = await launch('light');
    await pairMock(s.page);
    await s.page.goto(url('calendar'));
    check('Calendar: day groups shown', await seen(s.page.getByRole('heading').filter({ hasText: /Today|Tomorrow|Mon|Tue|Wed|Thu|Fri|Sat|Sun/ }), 10000));
    await s.browser.close();
  }

  // Spam: the demo has no spam rows until WP-M3's fixture views land; empty state or a row
  await viaMore(page, 'Spam');
  check('Spam view renders', await seen(page.getByText(/spam/i)));

  // Settings: change After send, reload, kept
  await viaMore(page, 'Settings');
  await page.getByRole('button', { name: /^After send/ }).first().click();
  await page.getByText('Move to Done', { exact: true }).first().click();
  await page.waitForTimeout(800);
  await page.reload();
  check('Settings: After send kept after reload', await seen(page.getByRole('button', { name: 'After send, Move to Done' }), 10000));

  if (SHOTS) {
    const shot = async (p, name) => { await p.waitForTimeout(700); await p.screenshot({ path: new URL(`m4-${name}.png`, OUT).pathname }); };
    for (const scheme of ['light', 'dark']) {
      const s = await launch(scheme);
      await demo(s.page);
      for (const [l, , key] of [['Activity', 0, 'activity'], ['Projects', 0, 'projects'], ['Rules', 0, 'rules'], ['Outbox & drafts', 0, 'outbox'],
        ['Calendar', 0, 'calendar'], ['Labels', 0, 'labels'], ['Settings', 0, 'settings']]) {
        await viaMore(s.page, l);
        await shot(s.page, `${key}-${scheme}`);
      }
      await s.browser.close();
    }
    const big = await launch('light');
    await demo(big.page, '&fontScale=1.3');
    await viaMore(big.page, 'Rules');
    await shot(big.page, 'rules-light-1.3');
    await viaMore(big.page, 'Settings');
    await shot(big.page, 'settings-light-1.3');
    await big.browser.close();
  }
} finally {
  await browser.close();
}
console.log(failed ? `${failed} failed` : 'all ok');
process.exit(failed ? 1 : 0);
