// Screenshots of the web export (docs/plans/mobile-r2.md, section 6) -> docs/design/mobile/.
//
//   (cd mobile && pnpm install && npx expo export --platform web)
//   DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist DEMO_SEND_FAILED=1 DEMO_SYNC_PROBLEM=1 <demo>   # :8099 (main)
//   DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist DEMO_ZERO=1 DEMO_ADDR=127.0.0.1:8097 <demo>   # zero
//   DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist DEMO_EMPTY=first DEMO_ADDR=127.0.0.1:8096 <demo>
//   node mobile/e2e/shots.mjs http://127.0.0.1:8099/m/ [zero-base] [first-base]
//
// The main demo is fresh-state sensitive (the reply send is undone, nothing else is kept).
// The v2 screens and sheets (former m3.mjs / m4.mjs shots) come from the same main demo, paired
// (real /api/v1, data in data.mjs), light + dark: m3-* sheets at font scale 1.3, m4-* screens at 1.0.
import { mkdirSync } from 'node:fs';
import { launch, pairMock, url, drag, cancelTo, toZero, BASE } from './lib.mjs';
import { DATA } from './data.mjs';
import { viaMore } from './steps-m4.mjs';

const OUT = new URL('../../docs/design/mobile/', import.meta.url).pathname;
mkdirSync(OUT, { recursive: true });
const withBase = (b) => (b ? b.replace(/\/?$/, '/') : null);
const ZERO = withBase(process.argv[3]);
const FIRST = withBase(process.argv[4]);

const settle = (page, ms = 1400) => page.waitForTimeout(ms);
const snap = async (page, name) => { await page.screenshot({ path: `${OUT}${name}.png` }); console.log('shot', name); };

async function pairAt(page, base) {
  await page.goto(`${base}pair?frame=1`);
  await page.getByText('Connect to my server').click();
  await page.getByPlaceholder('mail.example.com').fill(new URL(base).origin);
  await page.getByText('Continue', { exact: true }).click();
  await page.getByPlaceholder('ABCD1234').fill('ABCD1234');
  await page.getByText('Connect', { exact: true }).click();
  await page.waitForURL(/today/);
  await settle(page, 1800);
}

async function main(scheme) {
  const dark = scheme === 'dark';
  const sfx = dark ? '-dark' : '';
  const { browser, page } = await launch(scheme);

  if (!dark) {
    // 01 / 02: pair
    await page.goto(url('pair')); await settle(page);
    await snap(page, '01-pair');
    await page.getByText('Connect to my server').click();
    await page.getByPlaceholder('mail.example.com').fill(new URL(BASE).origin);
    await page.getByText('Continue', { exact: true }).click();
    await page.getByPlaceholder('ABCD1234').fill('ABCD12');
    await settle(page, 600);
    await snap(page, '02-pair-code');
    await page.getByPlaceholder('ABCD1234').fill('ABCD1234');
    await page.getByText('Connect', { exact: true }).click();
    await page.waitForURL(/today/);
  } else {
    await pairMock(page);
  }
  await settle(page, 1800);
  await snap(page, `03-today${sfx}`);

  if (!dark) {
    // 05 list with a stack row; 06 / 07 gestures; 08 shelf
    await page.getByText('Mail', { exact: true }).first().click();
    await settle(page, 1800);
    await snap(page, '05-list');

    const row = page.getByText("Deploy to staging failed").first();
    const box = await row.boundingBox();
    const y = box.y + 10;
    const s6 = await drag(page, 40, y, 330, true);
    await settle(page, 500);
    await snap(page, '06-list-swipe-done');
    await cancelTo(page, s6, y, 40);
    await settle(page, 900);

    const row2 = page.getByText("Deploy to staging failed").first();
    const b2 = await row2.boundingBox();
    const s7 = await drag(page, 360, b2.y + 10, 90);
    await settle(page, 1000);
    await snap(page, '07-list-later');
    await page.keyboard.press('Escape');
    await page.mouse.click(196, 120);
    await settle(page, 800);

    await page.getByLabel(/choose another view/).first().click();
    await settle(page, 900);
    await snap(page, '08-shelf');
    await page.keyboard.press('Escape');
    await page.mouse.click(196, 120);
  }

  // 10 thread
  await page.goto(url('thread/6000?view=done')); await settle(page, 2000);
  await snap(page, `10-thread${sfx}`);

  if (!dark) {
    // 11 html
    await page.goto(url('thread/6200?view=feed')); await settle(page, 1500);
    await page.getByText('Show original', { exact: true }).click().catch(() => {});
    await settle(page, 1800);
    // the demo newsletter starts with a tall blank placeholder image: show its text part
    await page.mouse.move(196, 500);
    await page.mouse.wheel(0, 820);
    await settle(page, 700);
    await snap(page, '11-thread-html');

    // 12 reply, 13 sent + undo
    await page.goto(url('thread/10?view=needs-answer')); await settle(page, 1500);
    await page.getByText('Reply', { exact: true }).last().click();
    await settle(page, 1200);
    await page.getByRole('textbox', { name: 'Message' }).fill('Thanks Maya, I will send my comments on Thursday.');
    await settle(page, 600);
    await snap(page, '12-reply');
    await page.getByLabel('Send').click();
    await settle(page, 900);
    await snap(page, '13-sent-undo');
    const un = page.getByText('Undo', { exact: true });
    if (await un.count()) await un.last().click().catch(() => {});

    // 16 search
    await page.goto(url('search')); await settle(page, 800);
    await page.getByLabel('Search mail').fill('review');
    await settle(page, 2000);
    await snap(page, '16-search');

    // 09 deck; 14 clear
    await page.goto(url('screener')); await settle(page, 1500);
    await snap(page, '09-deck');
    const sb = await page.getByText('Nora Lindqvist').first().boundingBox();
    const sd = await drag(page, 300, sb.y + 200, 700 / 3 + 20, true);
    await settle(page, 500);
    await snap(page, '09-deck-swipe');
    await cancelTo(page, sd, sb.y + 200, 300, 250);
    await page.goto(url('clear')); await settle(page, 1500);
    await snap(page, '14-clear');
  }
  await browser.close();
}

/** v2 screens (mobile2 WP-M3 / WP-M4) on the paired main demo. Opens sheets only, changes nothing. */
async function v2(scheme) {
  const D = DATA.server;
  const dark = scheme === 'dark';
  const { browser, page } = await launch(scheme);
  const seen = (loc, ms = 6000) => loc.first().waitFor({ state: 'visible', timeout: ms }).then(() => true, () => false);
  const btn = (name, exact = true) => page.getByRole('button', { name, exact });
  const open = async (path, q = '') => { await page.goto(url(path, q)); await settle(page, 1500); };
  const shot = async (name) => { await settle(page, 700); await snap(page, name); };
  await pairMock(page);

  // Today with the problems card (DEMO_SEND_FAILED=1 DEMO_SYNC_PROBLEM=1)
  await open('today');
  await page.mouse.move(196, 500);
  await page.mouse.wheel(0, 6000); // Problems is the last card: scroll to the end
  await settle(page, 700);
  await shot(`today-problems${dark ? '-dark' : ''}`);

  // M3 sheets at font scale 1.3 (m3-<name>.png light, m3-<name>-dark.png)
  const m3 = (name) => shot(`m3-${name}${dark ? '-dark' : ''}`);
  const sheet = async (row, name) => {
    await open(`thread/${D.thread.id}`, '&fontScale=1.3');
    await btn('More actions').click();
    await seen(page.getByText('Actions', { exact: true }));
    if (row) await btn(row).click();
    await m3(name);
  };
  await sheet(null, 'actions');
  await sheet('Label…', 'labels');
  await sheet('Remind me…', 'remind');
  await sheet('Delete in…', 'delete-in');
  await sheet('Create rule…', 'rule');
  await open(`thread/${D.invite}`, '&fontScale=1.3'); await m3('invite');
  await open('compose', `&thread=${D.thread.id}&mode=reply&fontScale=1.3`);
  await page.getByLabel('Message').fill('Hi'); await btn('Delivery options').click(); await m3('send');
  await open('list', '&fontScale=1.3');
  await page.locator('[data-testid^="select-"]').nth(0).click({ delay: 900 }); await m3('select');

  // M4 screens at 1.0 (m4-<name>-light|dark.png)
  const m4 = (name) => shot(`m4-${name}-${scheme}`);
  for (const [l, key] of [['Activity', 'activity'], ['Projects', 'projects'], ['Labels', 'labels'], ['Rules', 'rules'],
    ['Outbox & drafts', 'outbox'], ['Calendar', 'calendar'], ['Spam', 'spam'], ['Trash', 'trash'], ['Settings', 'settings']]) {
    await viaMore(page, l, seen);
    await settle(page, 800);
    await m4(key);
  }
  await viaMore(page, 'Projects', seen);
  await page.getByText(D.project.name, { exact: true }).first().click();
  await settle(page, 1500);
  await m4('project-mail');
  await page.getByRole('tab', { name: 'People' }).first().click();
  await m4('project-people');
  await viaMore(page, 'Rules', seen);
  await page.getByRole('button', { name: `Edit ${D.rules.edit}` }).first().click();
  await m4('rule-editor');
  const sig = (await (await fetch(`${new URL(BASE).origin}/api/v1/signatures`, { headers: { Authorization: 'Bearer mock' } })).json()).items[0].addr;
  await open(`signature?addr=${encodeURIComponent(sig)}`);
  await m4('signature');
  if (!dark) {
    // ?fontScale is read per page load, so open the screens directly
    for (const key of ['rules', 'settings']) { await open(key, '&fontScale=1.3'); await shot(`m4-${key}-light-1.3`); }
  }
  await browser.close();
}

await main('light');
await main('dark');
await v2('light');
await v2('dark');

if (ZERO) {
  console.log('to zero:', await toZero(ZERO));
  for (const scheme of ['light', 'dark']) {
    const { browser, page } = await launch(scheme);
    await pairAt(page, ZERO);
    if (scheme === 'light') await snap(page, '04-today-empty');
    await page.goto(`${ZERO}zero?frame=1`); await settle(page, 1800);
    await snap(page, `15-zero${scheme === 'dark' ? '-dark' : ''}`);
    await browser.close();
  }
}
if (FIRST) {
  const { browser, page } = await launch('light');
  await pairAt(page, FIRST);
  await snap(page, '17-first-sync');
  await browser.close();
}
