// v18 WP-C acceptance + screenshots (editing), against the mock demo with its fake Google on :8098:
//   DEMO_MOCK=1 cargo run -p email-server --example demo        (fresh process: the fake keeps writes in memory)
//   node web/e2e/calendar-edit.mjs [base] [outDir]
import { chromium } from 'playwright';
import { mkdirSync } from 'node:fs';
import assert from 'node:assert/strict';

const base = process.argv[2] ?? 'http://127.0.0.1:8099';
const out = process.argv[3] ?? new URL('../../docs/design/v18/', import.meta.url).pathname;
mkdirSync(out, { recursive: true });
// Dates are relative to the demo's "today" (Berlin day, like `now_day()` in examples/demo/calendar.rs), so
// the script no longer depends on the calendar day it runs on: seed ids are `weekly_<today + 7k days>`.
const DAY0 = Math.floor((Date.now() + 3600e3) / 86400e3);
const dstr = (n) => new Date((DAY0 + n) * 86400e3).toISOString().slice(0, 10);
const dcmp = (n) => dstr(n).replaceAll('-', '');
const dts = (n, h = 0) => (DAY0 + n) * 86400 + h * 3600;
const NOW = new Date(`${dstr(0)}T10:00:00Z`);
const hintDay = (n) => {
  const p = Object.fromEntries(new Intl.DateTimeFormat('en-GB', { weekday: 'short', day: 'numeric', month: 'short', timeZone: 'UTC' }).formatToParts(new Date((DAY0 + n) * 86400e3)).map((x) => [x.type, x.value]));
  return `${p.weekday} ${p.day} ${p.month}`;
};

const browser = await chromium.launch({ channel: 'chromium' }).catch(() => chromium.launch());
async function open({ width = 1440, height = 900, dark = false, hash = `#calendar?v=week&d=${dstr(0)}` } = {}) {
  const ctx = await browser.newContext({
    viewport: { width, height }, deviceScaleFactor: 2, locale: 'en-GB', timezoneId: 'Europe/Berlin',
    colorScheme: dark ? 'dark' : 'light',
  });
  const page = await ctx.newPage();
  await page.clock.setFixedTime(NOW);
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  if (process.env.DBG) page.on('console', (m) => console.log('console', m.text()));
  await page.goto(`${base}/${hash}`);
  await page.waitForSelector('#calendar .cal-body .cal-ev, #calendar .cal-body .cal-cell');
  await page.waitForTimeout(300);
  return { page, ctx, errors };
}
const shot = (page, name, opts = {}) => page.screenshot({ path: `${out}${name}`, ...opts });
const api = async (page, from, to) => (await (await page.request.get(`${base}/calendar/events?from=${from}&to=${to}&fresh=1`)).json()).events;
const DEC = [dts(-30), dts(30)];
const find = async (page, pred) => (await api(page, ...DEC)).filter(pred);
const blockBox = async (page, id) => page.locator(`.cal-col [data-ev="${id}"]`).first().boundingBox();
const colBox = async (page, day) => page.locator(`.cal-col[data-day="${day}"]`).boundingBox();
const yAt = (box, minutes) => box.y + (box.height * minutes) / 1440;
const waitToast = (page, re) => page.waitForFunction((s) => new RegExp(s).test(document.querySelector('#toast-root')?.textContent ?? ''), re.source);
// waitToast can match a "Saved" toast left over from the previous step, so steps that read the
// backend right after a save poll for the expected state instead of trusting the toast.
const until = async (fn, ms = 10000) => {
  const t0 = Date.now();
  for (;;) {
    const v = await fn();
    if (v) return v;
    if (Date.now() - t0 > ms) throw new Error('timed out waiting for the saved state');
    await new Promise((r) => setTimeout(r, 150));
  }
};
const results = [];
const step = async (name, fn) => { await fn(); results.push(name); console.log('ok', name); };

const { page, ctx, errors } = await open();

await step('quick add: preview, ghost, Enter saves with one attendee', async () => {
  await page.keyboard.press('q');
  await page.keyboard.type('Lunch with ana@x.example tomorrow 12:30 at Luna');
  await page.waitForSelector('.cal-quick-hint:not([hidden])');
  const hint = await page.textContent('.cal-quick-hint');
  assert.match(hint, new RegExp(`Lunch · ${hintDay(1)}, 12:30-13:30 · Luna · 1 guest`));
  assert.equal(await page.locator(`.cal-col[data-day="${dstr(1)}"] .cal-ev.ghost`).count(), 1);
  await shot(page, 'quick-add-preview.png');
  await page.keyboard.press('Enter');
  await page.waitForSelector('dialog.cal-choice.notify');
  await shot(page, 'notify-choice.png');
  await page.keyboard.press('d');
  await waitToast(page, /Saved/);
  await page.waitForFunction((d) => [...document.querySelectorAll(`.cal-col[data-day="${d}"] [data-ev]`)].some((e) => e.textContent.includes('Lunch')), dstr(1));
  const ev = await find(page, (e) => e.summary === 'Lunch');
  assert.equal(ev.length, 1);
  assert.equal(ev[0].location, 'Luna');
  assert.deepEqual(ev[0].attendees.map((a) => a.email), ['ana@x.example']);
});

await step('z undoes the quick add', async () => {
  await page.keyboard.press('z');
  await waitToast(page, /Undone/);
  assert.equal((await find(page, (e) => e.summary === 'Lunch')).length, 0);
});

await step('drag on empty creates (popover, Enter)', async () => {
  if (process.env.DBG) await page.evaluate(() => { for (const t of ['pointerdown','pointerup','click','toggle']) document.addEventListener(t, (e) => console.log(t, e.target.className, e.newState ?? ''), true); });
  const col = await colBox(page, `${dstr(2)}`);
  await page.mouse.move(col.x + col.width / 2, yAt(col, 18 * 60 + 5));
  await page.mouse.down();
  await page.mouse.move(col.x + col.width / 2, yAt(col, 19 * 60), { steps: 6 });
  await page.waitForSelector(`.cal-col[data-day="${dstr(2)}"] .cal-ev.ghost`);
  await shot(page, 'drag-create.png');
  await page.mouse.up();
  await page.waitForSelector('.cal-create:popover-open');
  assert.match(await page.textContent('.cal-create .cc-when'), /18:00-19:00/);
  await page.keyboard.type('Dentist');
  await shot(page, 'quick-create-popover.png');
  await page.keyboard.press('Enter');
  await waitToast(page, /Saved/);
  const ev = await find(page, (e) => e.summary === 'Dentist');
  assert.equal(ev.length, 1);
  assert.equal(ev[0].start_ts, dts(2, 17));
});

await step('drag-move and resize persist after reload; z undoes each', async () => {
  const id = (await find(page, (e) => e.summary === 'Dentist'))[0].id;
  let b = await blockBox(page, id);
  const col11 = await colBox(page, `${dstr(3)}`);
  await page.mouse.move(b.x + b.width / 2, b.y + 10);
  await page.mouse.down();
  await page.mouse.move(col11.x + col11.width / 2, b.y + 10 + (col11.height * 60) / 1440, { steps: 8 });
  await page.mouse.up();
  await waitToast(page, /Saved/);
  let ev = (await find(page, (e) => e.id === id))[0];
  assert.equal(ev.start_ts, dts(3, 18));
  await page.reload();
  await page.waitForSelector(`.cal-col[data-day="${dstr(3)}"] [data-ev="${id}"]`);
  await page.keyboard.press('z');
  // Undo is per tab session: after a reload there is nothing to undo, so check the toast says so.
  await waitToast(page, /Nothing to undo/);
  b = await blockBox(page, id);
  await page.mouse.move(b.x + b.width / 2, b.y + b.height - 2);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2, b.y + b.height - 2 + (col11.height * 30) / 1440, { steps: 6 });
  await page.mouse.up();
  await waitToast(page, /Saved/);
  ev = (await find(page, (e) => e.id === id))[0];
  assert.equal(ev.end_ts - ev.start_ts, 90 * 60);
  await shot(page, 'undo-toast.png');
  await page.keyboard.press('z');
  await waitToast(page, /Undone/);
  ev = (await find(page, (e) => e.id === id))[0];
  assert.equal(ev.end_ts - ev.start_ts, 60 * 60);
  // Move back with the keyboard-free path and undo it.
  b = await blockBox(page, id);
  await page.mouse.move(b.x + b.width / 2, b.y + 10);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2, b.y + 10 + (col11.height * 120) / 1440, { steps: 6 });
  await page.mouse.up();
  await waitToast(page, /Saved/);
  assert.equal((await find(page, (e) => e.id === id))[0].start_ts, dts(3, 20));
  await page.keyboard.press('z');
  await waitToast(page, /Undone/);
  assert.equal((await find(page, (e) => e.id === id))[0].start_ts, dts(3, 18));
});

await step('Esc cancels a drag', async () => {
  const id = (await find(page, (e) => e.summary === 'Dentist'))[0].id;
  const b = await blockBox(page, id);
  await page.mouse.move(b.x + b.width / 2, b.y + 10);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2, b.y + 80, { steps: 4 });
  await page.keyboard.press('Escape');
  await page.mouse.up();
  await page.waitForTimeout(300);
  assert.equal((await find(page, (e) => e.id === id))[0].start_ts, dts(3, 18));
  assert.equal(await page.locator('.cal-ev.ghost').count(), 0);
});

await step('editor: new with guests and repeat', async () => {
  await page.keyboard.press('Escape');
  await page.locator('button.cal-new').click();
  await page.waitForSelector('.cal-create:popover-open');
  await page.keyboard.type('Planning');
  await page.keyboard.press('Tab');
  await page.waitForSelector('dialog.cal-editor[open]');
  await shot(page, 'editor-new.png');
  await page.fill('dialog.cal-editor input[name=to]', 'bo@x.example, cy@x.example');
  await page.selectOption('dialog.cal-editor select[aria-label=Repeat]', 'weekly');
  await page.fill('dialog.cal-editor input[placeholder="Add place"]', 'Room 2');
  assert.match(await page.textContent('.ce-what'), /invites 2 guests · repeats/);
  await shot(page, 'editor-guests-repeat.png');
  await page.keyboard.press('Control+Enter');
  await page.waitForSelector('dialog.cal-choice.notify');
  await page.keyboard.press('s');
  await waitToast(page, /Saved/);
  const ev = await find(page, (e) => e.summary === 'Planning');
  assert.ok(ev.length >= 1);
  const sent = await (await page.request.get('http://127.0.0.1:8098/debug/send-updates')).text();
  assert.match(sent, /all/);
});

const weekly = async () => (await find(page, (e) => e.recurring_id === 'weekly')).sort((a, b) => a.start_ts - b.start_ts);

await step('series: "This event" leaves the others', async () => {
  const before = await weekly();
  const target = before.find((e) => e.id === `weekly_${dcmp(7)}`);
  await page.goto(`${base}/#calendar?v=week&d=${dstr(7)}`);
  await page.waitForSelector(`[data-ev="weekly_${dcmp(7)}"]`);
  await page.locator(`.cal-col [data-ev="weekly_${dcmp(7)}"]`).click();
  await page.waitForSelector('#cal-pop:popover-open');
  await page.keyboard.press('e');
  await page.waitForSelector('dialog.cal-editor[open]');
  await page.fill('dialog.cal-editor .ce-title', 'Weekly sync (just this)');
  await page.keyboard.press('Control+Enter');
  await page.waitForSelector('dialog.cal-choice.scope');
  await shot(page, 'scope-dialog.png');
  await page.keyboard.press('1');
  await waitToast(page, /Saved/);
  const after = await until(async () => {
    const a = await weekly();
    return a.find((e) => e.id === `weekly_${dcmp(7)}`)?.summary === 'Weekly sync (just this)' ? a : null;
  });
  assert.equal(after.find((e) => e.id === `weekly_${dcmp(7)}`).summary, 'Weekly sync (just this)');
  assert.equal(after.find((e) => e.id === `weekly_${dcmp(14)}`).summary, target.summary);
});

await step('series: "All events" moves all', async () => {
  const before = await weekly();
  const b = await blockBox(page, `weekly_${dcmp(7)}`);
  const col = await colBox(page, `${dstr(7)}`);
  await page.mouse.move(b.x + b.width / 2, b.y + 8);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2, b.y + 8 + (col.height * 60) / 1440, { steps: 6 });
  await page.mouse.up();
  await page.waitForSelector('dialog.cal-choice.scope');
  await page.keyboard.press('3');
  await waitToast(page, /Saved/);
  const w29b = before.find((e) => e.id === `weekly_${dcmp(21)}`);
  const w29a = await until(async () => {
    const e = (await weekly()).find((x) => x.id === `weekly_${dcmp(21)}`);
    return e && e.start_ts !== w29b.start_ts ? e : null;
  });
  assert.equal(w29a.start_ts - w29b.start_ts, 3600);
});

await step('series: "This and following" splits', async () => {
  await page.goto(`${base}/#calendar?v=week&d=${dstr(14)}`);
  await page.waitForSelector(`.cal-col [data-ev="weekly_${dcmp(14)}"]`);
  await page.locator(`.cal-col [data-ev="weekly_${dcmp(14)}"]`).click();
  await page.keyboard.press('e');
  await page.waitForSelector('dialog.cal-editor[open]');
  await page.fill('dialog.cal-editor .ce-title', 'Weekly sync v2');
  await page.keyboard.press('Control+Enter');
  await page.waitForSelector('dialog.cal-choice.scope');
  await page.keyboard.press('2');
  await waitToast(page, /Saved/);
  const all = await until(async () => {
    const a = await find(page, (e) => /^Weekly sync/.test(e.summary));
    return a.some((e) => e.summary === 'Weekly sync v2') ? a : null;
  });
  const early = all.filter((e) => e.start_ts < dts(12) && e.recurring_id === 'weekly');
  const late = all.filter((e) => e.start_ts >= dts(14));
  assert.ok(early.length >= 1);
  assert.ok(late.length >= 1 && late.every((e) => e.summary === 'Weekly sync v2' && e.recurring_id !== 'weekly'));
});

await step('delete with guests asks send / don\'t send; mock gets sendUpdates', async () => {
  await page.goto(`${base}/#calendar?v=week&d=${dstr(0)}`);
  await page.waitForSelector('.cal-col [data-ev="offsite"]');
  await page.locator('.cal-col [data-ev="offsite"]').click();
  await page.keyboard.press('#');
  await page.waitForSelector('dialog.cal-choice.notify');
  await page.keyboard.press('d');
  await waitToast(page, /Deleted/);
  assert.equal((await find(page, (e) => e.id === 'offsite')).length, 0);
  assert.match(await (await page.request.get('http://127.0.0.1:8098/debug/send-updates')).text(), /none/);
  await page.keyboard.press('z');
  await waitToast(page, /Undone/);
  assert.equal((await find(page, (e) => e.summary === 'Offsite planning')).length, 1);
});

await step('y on the pending invitation accepts', async () => {
  await page.locator('.cal-col [data-ev="roadmap"]').click();
  await page.waitForSelector('#cal-pop:popover-open');
  await shot(page, 'rsvp-popover.png');
  await page.keyboard.press('y');
  await waitToast(page, /Going: Yes/);
  assert.equal((await find(page, (e) => e.id === 'roadmap'))[0].my_status, 'accepted');
});

await step('forced 412 shows "Changed elsewhere, reloaded"', async () => {
  await page.route(/\/calendar\/events\/coffee$/, (r) => (r.request().method() === 'POST' ? r.fulfill({ status: 409, json: { error: 'changed' } }) : r.continue()));
  const b = await blockBox(page, 'coffee');
  await page.mouse.move(b.x + b.width / 2, b.y + 8);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2, b.y + 80, { steps: 5 });
  await page.mouse.up();
  await waitToast(page, /Changed elsewhere, reloaded/);
  await page.unroute(/\/calendar\/events\/coffee$/);
});

await step('forced 502 snaps back with a toast', async () => {
  await page.route(/\/calendar\/events\/coffee$/, (r) => (r.request().method() === 'POST' ? r.fulfill({ status: 502, json: { error: 'google', reason: 'backendError' } }) : r.continue()));
  await page.waitForSelector('.cal-col [data-ev="coffee"]');
  await page.waitForTimeout(200);
  const b0 = await blockBox(page, 'coffee');
  await page.mouse.move(b0.x + b0.width / 2, b0.y + 8);
  await page.mouse.down();
  await page.mouse.move(b0.x + b0.width / 2, b0.y + 120, { steps: 5 });
  await page.mouse.up();
  await waitToast(page, /Couldn't save to Google Calendar/);
  await page.waitForSelector('.cal-col [data-ev="coffee"]:not(.drag-src)');
  await page.waitForTimeout(100);
  const b1 = await blockBox(page, 'coffee');
  assert.ok(Math.abs(b1.y - b0.y) < 2, 'snapped back');
  await page.unroute(/\/calendar\/events\/coffee$/);
});

assert.deepEqual(errors, []);
await ctx.close();

await step('read-only mode shows no edit affordances', async () => {
  const c = await browser.newContext({ viewport: { width: 1440, height: 900 }, locale: 'en-GB', timezoneId: 'Europe/Berlin' });
  const p = await c.newPage();
  await p.clock.setFixedTime(NOW);
  await p.route(/\/calendar\/events\?/, async (r) => {
    const res = await r.fetch();
    const j = await res.json();
    r.fulfill({ json: { ...j, writable: false, connected: false } });
  });
  await p.goto(`${base}/#calendar?v=week&d=${dstr(0)}`);
  await p.waitForSelector('.cal-col [data-ev="coffee"]');
  await p.waitForTimeout(300);
  assert.ok(await p.locator('button.cal-new').isHidden());
  await p.locator('.cal-col [data-ev="coffee"]').click();
  assert.equal(await p.locator('#cal-pop [data-pop=edit]').count(), 0);
  await p.keyboard.press('Escape');
  const col = await p.locator(`.cal-col[data-day="${dstr(2)}"]`).boundingBox();
  await p.mouse.move(col.x + 20, yAt(col, 600));
  await p.mouse.down();
  await p.mouse.move(col.x + 20, yAt(col, 700), { steps: 4 });
  await p.mouse.up();
  assert.equal(await p.locator('.cal-create:popover-open, .cal-ev.ghost').count(), 0);
  await c.close();
});

await step('editor at 390 px', async () => {
  const c = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, locale: 'en-GB', timezoneId: 'Europe/Berlin' });
  const p = await c.newPage();
  await p.clock.setFixedTime(NOW);
  await p.goto(`${base}/#calendar?v=day&d=${dstr(0)}`);
  await p.waitForSelector('.cal-col [data-ev="coffee"]');
  await p.locator('.cal-col [data-ev="coffee"]').click();
  await p.keyboard.press('e');
  await p.waitForSelector('dialog.cal-editor[open]');
  await p.waitForTimeout(200);
  await p.screenshot({ path: `${out}editor-390.png` });
  await c.close();
});

await browser.close();
console.log(`${results.length} steps ok`);
