// WP-M4 steps: the More screens (Activity, Projects, Labels, Rules, Sent, Outbox, Calendar, Spam, Trash,
// Settings). Rules / Outbox / Settings change data (server mode keeps it).
import { url } from './lib.mjs';

export const MORE_ROWS = [
  ['Activity', /\/activity/], ['Projects', /\/projects/], ['Labels', /\/labels/], ['Rules', /\/rules/],
  ['Sent', /view=sent/], ['Outbox & drafts', /\/outbox/], ['Calendar', /\/calendar/], ['Spam', /view=spam/], ['Trash', /view=trash/],
  ['Settings', /\/settings/],
];
const esc = (s) => s.replace(/[&.*+?^${}()|[\]\\]/g, '\\$&');
const btn = (page, name) => page.getByRole('button', { name, exact: true });

/** Open a More row from Today. */
export async function viaMore(page, label, seen) {
  await page.goto(url('today'));
  await btn(page, 'More').first().click();
  const row = page.getByRole('button', { name: new RegExp(`^${esc(label)}(,|$)`) });
  if (!(await seen(row.last()))) return false;
  await page.waitForTimeout(400); // sheet slides in
  // take the lowest match (the sheet's row, not something under the backdrop)
  let pick = row.last(), y = -1;
  for (const r of await row.all()) {
    const b = await r.boundingBox().catch(() => null);
    if (b && b.y > y) { y = b.y; pick = r; }
  }
  await pick.click();
  await page.waitForTimeout(700);
  return true;
}

export async function m4({ page, check, seen, gone, D, demo }) {
  const more = (l) => viaMore(page, l, seen);
  await page.goto(url('today'));
  await btn(page, 'More').first().click();
  for (const [l] of MORE_ROWS) check(`More lists ${l}`, await seen(page.getByRole('button', { name: new RegExp(`^${esc(l)}`) })));
  check('no row says coming soon', (await page.getByText('Coming soon').count()) === 0);

  // each opens and Back returns (the More sheet was on Today)
  for (const [l, re] of MORE_ROWS) {
    const ok = await more(l);
    const at = ok && re.test(page.url());
    const back = btn(page, 'Back');
    const closed = at && (await seen(back)) && (await back.first().click().then(() => page.waitForURL(/\/today/, { timeout: 6000 })).then(() => true, () => false));
    check(`${l}: opens and Back returns to Today`, at && closed);
  }

  // Activity range chips
  await more('Activity');
  const week = page.getByRole('tab', { name: '7 days' });
  await week.first().click();
  check('Activity: 7 days chip selected', (await week.first().getAttribute('aria-selected')) === 'true');
  await page.getByRole('tab', { name: '24 h' }).first().click();
  check('Activity: 24 h chip selected', (await page.getByRole('tab', { name: '24 h' }).first().getAttribute('aria-selected')) === 'true');
  check('Activity: Rules at work', await seen(page.getByText('Rules at work')));

  // Projects -> project -> Mail / People
  await more('Projects');
  // Project names are also row chips on screens kept mounted under this one: click the visible one.
  await page.getByText(D.project.name, { exact: true }).filter({ visible: true }).first().click();
  await page.waitForURL(/\/project\?/, { timeout: 6000 }).catch(() => {});
  check(`Projects -> ${D.project.name}`, D.project.url.test(page.url()));
  await page.getByRole('tab', { name: 'People' }).first().click();
  check('project People tab lists people', await seen(page.getByText(/@/).nth(0)));
  await page.getByRole('tab', { name: 'Mail' }).first().click();
  check('project Mail tab selected', (await page.getByRole('tab', { name: 'Mail' }).first().getAttribute('aria-selected')) === 'true');

  // Rules: switch off, reorder, edit name, delete with confirm
  const R = D.rules;
  await more('Rules');
  const sw = page.locator(`input[aria-label="${R.toggle} enabled"]`).first(); // RN web: div[role=switch] wraps an input
  const on = () => sw.evaluate((e) => e.checked);
  const before = await on();
  await sw.evaluate((e) => e.click()); // RN web: the checkbox is an invisible input over the track
  await page.waitForTimeout(500);
  check('Rules: switch flips', (await on()) !== before);
  await btn(page, 'Reorder').first().click();
  await page.getByRole('button', { name: `Move down, ${R.down}` }).first().click();
  await page.waitForTimeout(600);
  const firstDown = await page.getByRole('button', { name: /^Move down, / }).first().getAttribute('aria-label');
  check(`Rules: reorder moved ${R.down} down`, !!firstDown && !firstDown.includes(R.down));
  await btn(page, 'Done').first().click();
  await page.getByRole('button', { name: `Edit ${R.edit}` }).first().click();
  await page.getByLabel('Rule name').first().fill(`${R.edit} (kept)`);
  await btn(page, 'Save').last().click();
  check('Rules: name edited', await seen(page.getByText(`${R.edit} (kept)`, { exact: true })));
  await page.getByRole('button', { name: `Edit ${R.del}` }).first().click();
  await btn(page, 'Delete rule').last().click();
  check('Rules: delete asks first', await seen(page.getByText('Delete for good?')));
  await btn(page, 'Delete').last().click();
  check('Rules: deleted', await gone(page.getByRole('button', { name: `Edit ${R.del}` })));

  // Outbox: discard failed, send scheduled now (first scheduled row = earliest send_at)
  await more('Outbox & drafts');
  check('Outbox: failed send listed', await seen(page.getByText(D.outbox.failed).first()));
  await btn(page, 'Discard').first().click();
  check('Outbox: discard asks first', await seen(page.getByText('Discard this message for good?')));
  await btn(page, 'Discard').first().click();
  check('Outbox: failed send discarded', await gone(page.getByText(D.outbox.failed, { exact: true })));
  await btn(page, 'Send now').first().click();
  check('Outbox: scheduled sent now', await gone(page.getByText(D.outbox.sentNow, { exact: true })));

  // Calendar: server = the demo's agenda (fake Google); fixture = a dated snapshot, so the next
  // 14 days may be empty there: day groups or the empty state
  await more('Calendar');
  const days = page.getByRole('heading').filter({ hasText: /Today|Tomorrow|Mon|Tue|Wed|Thu|Fri|Sat|Sun/ });
  check('Calendar: day groups shown', await seen(demo ? days.or(page.getByText('Nothing in the next two weeks.')) : days, 10000));

  // Sent: my threads, rows name the recipient ("To: …")
  await more('Sent');
  check('Sent rows show "To: …"', await seen(page.getByText(/^To: /).first(), 10000));

  // Spam: empty state or a row
  await more('Spam');
  check('Spam view renders', await seen(page.getByText(/spam/i)));

  // Settings: change After send (to whichever of Done / Waiting it is not: the mock demo starts on
  // Done, the fixture on Stay), reload, kept
  await more('Settings');
  const row = page.getByRole('button', { name: /^After send/ }).first();
  const to = /Done/.test(await row.getAttribute('aria-label')) ? 'Move to Waiting' : 'Move to Done';
  await row.click();
  await page.getByText(to, { exact: true }).last().click();
  await page.waitForTimeout(800);
  await page.reload();
  check(`Settings: After send "${to}" kept after reload`, await seen(page.getByRole('button', { name: `After send, ${to}` }), 10000));
}
