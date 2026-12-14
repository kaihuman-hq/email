// WP-M3 acceptance (fixture back end, "Try the demo"): thread actions sheet, label picker + undo,
// mute, remind, delete in, invite Accept, attachment, forward, send later, multi-select, rule from
// mail; then shots of each sheet at font scale 1.3 (docs/design/mobile/m3-*.png). Exit 1 on a miss.
// Q2 folds these steps into flow.mjs.
//
//   (cd mobile && npx expo export --platform web)
//   DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist <demo binary>
//   node mobile/e2e/m3.mjs http://127.0.0.1:8099/m/
import { launch, url } from './lib.mjs';

let failed = 0;
const check = (name, ok) => { console.log(ok ? 'ok  ' : 'FAIL', name); if (!ok) failed++; };
const seen = async (loc, ms = 6000) => loc.first().waitFor({ state: 'visible', timeout: ms }).then(() => true, () => false);
const gone = async (loc, ms = 6000) => loc.first().waitFor({ state: 'hidden', timeout: ms }).then(() => true, () => false);
const shots = process.argv.includes('--no-shots') ? null : new URL('../../docs/design/mobile/', import.meta.url).pathname;

const { browser, page } = await launch('light');
const btn = (name, exact = true) => page.getByRole('button', { name, exact });
/** Fresh demo state (the fixture lives in memory), then open a path. */
async function open(path, q = '') {
  await page.goto(url(path, q));
  await page.waitForTimeout(1500);
}
async function actions() {
  await btn('More actions').click();
  await seen(page.getByText('Actions', { exact: true }));
}

try {
  await page.goto(url('', '&demo=1'));
  check('demo starts on Today', await page.waitForURL(/today/, { timeout: 10000 }).then(() => true, () => false));

  // Label -> chip -> undo
  await open('thread/1001');
  await actions();
  await btn('Label…').click();
  await page.getByRole('checkbox', { name: 'Receipts' }).click();
  await btn('Done · 1 change').click();
  const chip = page.getByText(/·\s+Receipts/);
  check('label shows on the thread', await seen(chip));
  await page.getByText('Undo', { exact: true }).last().click();
  check('undo pill removes the label', await gone(chip));

  // Mute (leaves the thread)
  await actions();
  await btn('Muted, off').click();
  check('mute: pill "Muted"', await seen(page.getByText('Muted', { exact: true })));

  // Remind tomorrow
  await open('thread/1001');
  await actions();
  await btn('Remind me…').click();
  await btn(/^Tomorrow/, false).click();
  check('remind: pill "Reminder …"', await seen(page.getByText(/^Reminder /)));

  // Delete in 30 days shows the date
  await actions();
  await btn(/^In 30 days/, false).click().catch(async () => { await btn('Delete in…').click(); await btn(/^In 30 days/, false).click(); });
  check('delete in 30 d shows the date', await seen(page.getByText(/Deletes \w{3} \d+ \w{3}/)));

  // Invite: first tap arms ("Tap again to accept"), the second sends; Accept pressed, pill with undo
  await open('thread/1012');
  const accept = page.getByRole('radio', { name: 'Accept' });
  check('invite card shown', await seen(accept));
  await accept.click();
  check('first tap arms', await seen(page.getByText('Tap again to accept', { exact: true })));
  await accept.click();
  check('Accept pressed', await accept.getAttribute('aria-checked').then((v) => v === 'true'));
  check('pill "Accepted · moved to Done"', await seen(page.getByText('Accepted · moved to Done')));

  // Attachment chip opens the URL (web)
  const att = page.getByRole('button', { name: /^agenda\.pdf, PDF/ });
  const pop = page.waitForEvent('popup', { timeout: 5000 }).then((p) => p.url(), () => '');
  await att.click();
  check('attachment tap opens its URL', /attachment-5101-1/.test(await pop));

  // Forward from the reply bar
  await open('thread/1001');
  await btn('Forward').click();
  check('forward opens compose with Fwd:', await page.waitForURL(/mode=forward/, { timeout: 5000 }).then(() => true, () => false)
    && await seen(page.getByRole('heading', { name: 'Forward' })) && (await page.content()).includes('Fwd: Dinner on Friday?'));

  // Send later from a reply
  await open('compose', '&thread=1001&mode=reply');
  await page.getByLabel('Message').fill('Seven thirty works.');
  await btn('Delivery options').click();
  await btn(/^Tomorrow/, false).click();
  check('send later: pill "Scheduled"', await seen(page.getByText(/^Scheduled · /)));

  // Multi-select: long-press an avatar, two more, Done
  await open('list');
  const avatars = page.locator('[data-testid^="select-"]');
  await seen(avatars);
  await avatars.nth(0).click({ delay: 900 });
  await avatars.nth(1).click();
  await avatars.nth(2).click();
  check('3 selected', await seen(page.getByText('3 selected', { exact: true })));
  await page.getByRole('button', { name: 'Done', exact: true }).last().click();
  check('bulk Done: pill "3 done"', await seen(page.getByText('3 done', { exact: true })));

  // Rule from mail
  await open('thread/1001');
  await actions();
  await btn('Create rule…').click();
  check('rule: live count', await seen(page.getByText(/conversations? match/)));
  await page.getByText('Done (archive)', { exact: true }).click();
  await btn('Create').click();
  check('rule: pill "Rule created · applied to N"', await seen(page.getByText(/^Rule created · applied to \d+/)));

  // Shots at font scale 1.3: actions, label, remind, delete in, rule, invite, send, select bar
  if (shots) {
    const shot = async (name) => { await page.waitForTimeout(700); await page.screenshot({ path: `${shots}m3-${name}.png` }); };
    const sheet = async (row, name) => { await open('thread/1001', '&fontScale=1.3'); await actions(); if (row) await btn(row).click(); await shot(name); };
    await sheet(null, 'actions');
    await sheet('Label…', 'labels');
    await sheet('Remind me…', 'remind');
    await sheet('Delete in…', 'delete-in');
    await sheet('Create rule…', 'rule');
    await open('thread/1012', '&fontScale=1.3'); await shot('invite');
    await open('compose', '&thread=1001&mode=reply&fontScale=1.3'); await page.getByLabel('Message').fill('Hi'); await btn('Delivery options').click(); await shot('send');
    await open('list', '&fontScale=1.3'); await page.locator('[data-testid^="select-"]').nth(0).click({ delay: 900 }); await shot('select');
    console.log('shots in', shots);
  }
} finally {
  await browser.close();
}
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
