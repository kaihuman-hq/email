// WP-M3 steps: thread actions sheet, label picker + undo, mute, remind, delete in, invite Accept,
// attachment, forward, send later, multi-select, rule from mail. Changes data (server mode keeps it).
import { url } from './lib.mjs';

export async function m3({ page, check, seen, hidden, D }) {
  const btn = (name, exact = true) => page.getByRole('button', { name, exact });
  // demo mode: a goto resets the fixture; server mode: data carries over (one fresh demo per run)
  const open = async (path, q = '') => { await page.goto(url(path, q)); await page.waitForTimeout(1500); };
  const actions = async () => { await btn('More actions').click(); await seen(page.getByText('Actions', { exact: true })); };
  const T = D.thread.id;

  // Label -> chip -> undo
  await open(`thread/${T}`);
  await actions();
  await btn('Label…').click();
  await page.getByRole('checkbox', { name: D.label }).click();
  await btn('Done · 1 change').click();
  const chip = page.getByText(new RegExp(`·\\s+${D.label}`));
  check('label shows on the thread', await seen(chip));
  await page.getByText('Undo', { exact: true }).last().click();
  check('undo pill removes the label', await hidden(chip));

  // Mute (leaves the thread)
  await actions();
  await btn('Muted, off').click();
  check('mute: pill "Muted"', await seen(page.getByText('Muted', { exact: true })));

  // Remind tomorrow
  await open(`thread/${T}`);
  await actions();
  await btn('Remind me…').click();
  await btn(/^Tomorrow/, false).click();
  check('remind: pill "Reminder …"', await seen(page.getByText(/^Reminder /)));

  // Delete in 30 days shows the date
  await actions();
  await btn(/^In 30 days/, false).click().catch(async () => { await btn('Delete in…').click(); await btn(/^In 30 days/, false).click(); });
  check('delete in 30 d shows the date', await seen(page.getByText(/Deletes \w{3} \d+ \w{3}/)));

  // Invite: first tap arms ("Tap again to accept"), the second sends; Accept pressed, pill with undo
  await open(`thread/${D.invite}`);
  const accept = page.getByRole('radio', { name: 'Accept' });
  check('invite card shown', await seen(accept));
  await accept.click();
  check('first tap arms', await seen(page.getByText('Tap again to accept', { exact: true })));
  await accept.click();
  check('Accept pressed', await accept.getAttribute('aria-checked').then((v) => v === 'true'));
  check('pill "Accepted · moved to Done"', await seen(page.getByText('Accepted · moved to Done')));

  // Attachment chip opens the URL (web)
  if (D.attachment.thread !== D.invite) await open(`thread/${D.attachment.thread}`);
  const att = page.getByRole('button', { name: D.attachment.name });
  // fixture: an about:blank#… popup; server: the popup's request turns into a download (its URL
  // never commits), so watch the request too
  const pop = page.waitForEvent('popup', { timeout: 5000 }).then((p) => p.url(), () => '');
  const req = page.context().waitForEvent('request', { predicate: (r) => D.attachment.url.test(r.url()), timeout: 5000 }).then((r) => r.url(), () => '');
  await att.first().click();
  check('attachment tap opens its URL', D.attachment.url.test(await pop) || D.attachment.url.test(await req));

  // Forward from the reply bar
  await open(`thread/${T}`);
  await btn('Forward').click();
  check('forward opens compose with Fwd:', await page.waitForURL(/mode=forward/, { timeout: 5000 }).then(() => true, () => false)
    && await seen(page.getByRole('heading', { name: 'Forward' })) && (await page.content()).includes(`Fwd: ${D.thread.subject}`));

  // Send later from a reply
  await open('compose', `&thread=${T}&mode=reply`);
  await page.getByLabel('Message').fill('Seven thirty works.');
  await btn('Delivery options').click();
  await btn(/^Tomorrow/, false).click();
  check('send later: pill "Scheduled"', await seen(page.getByText(/^Scheduled · /)));

  // Multi-select: long-press an avatar, two more, Done
  await open('list');
  const avatars = page.locator('[data-testid^="select-"]');
  await seen(avatars);
  await avatars.nth(2).evaluate((e) => e.scrollIntoView({ block: 'center' })); // below the To do card
  await avatars.nth(0).click({ delay: 900 });
  await avatars.nth(1).click();
  await avatars.nth(2).click();
  check('3 selected', await seen(page.getByText('3 selected', { exact: true })));
  await page.getByRole('button', { name: 'Done', exact: true }).last().click();
  check('bulk Done: pill "3 done"', await seen(page.getByText('3 done', { exact: true })));

  // Select button, then Delete in the bar removes the selected rows
  await open('list');
  await seen(avatars);
  const picked = [await avatars.nth(0).getAttribute('data-testid'), await avatars.nth(1).getAttribute('data-testid')];
  await btn('Select').first().click();
  await avatars.nth(0).click();
  await avatars.nth(1).click();
  check('Select button: 2 selected', await seen(page.getByText('2 selected', { exact: true })));
  await page.getByRole('button', { name: 'Delete', exact: true }).last().click();
  check('bulk Delete: pill "2 deleted"', await seen(page.getByText('2 deleted', { exact: true })));
  check('bulk Delete: rows gone', await page.waitForFunction((ids) => ids.every((id) => !document.querySelector(`[data-testid="${id}"]`)), picked, { timeout: 5000 }).then(() => true, () => false));

  // Rule from mail
  await open(`thread/${T}`);
  await actions();
  await btn('Create rule…').click();
  check('rule: live count', await seen(page.getByText(/conversations? match/)));
  await page.getByText('Done (archive)', { exact: true }).click();
  await btn('Create').click();
  check('rule: pill "Rule created · applied to N"', await seen(page.getByText(/^Rule created · applied to \d+/)));
}
