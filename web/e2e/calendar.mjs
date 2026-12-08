// v18 WP-B acceptance + screenshots for the calendar views, against the mock demo:
//   DEMO_MOCK=1 cargo run -p email-server --example demo   (http://127.0.0.1:8099)
//   node web/e2e/calendar.mjs [base] [outDir]
// Until the backend route exists, `/calendar` (shell) and `/calendar/events` are served from
// `web/src/calendar/fixture.json` by request interception; with WP-A merged set CAL_REAL=1.
import { chromium } from 'playwright';
import { readFileSync, mkdirSync } from 'node:fs';
import assert from 'node:assert/strict';

const base = process.argv[2] ?? 'http://127.0.0.1:8099';
const out = process.argv[3] ?? new URL('../../docs/design/v18/', import.meta.url).pathname;
mkdirSync(out, { recursive: true });
const fx = JSON.parse(readFileSync(new URL('../src/calendar/fixture.json', import.meta.url), 'utf8'));

async function intercept(page) {
  if (process.env.CAL_REAL) return;
  await page.route(/\/calendar\/events\?/, (route) => {
    const q = new URL(route.request().url()).searchParams;
    const from = Number(q.get('from'));
    const to = Number(q.get('to'));
    const events = fx.events.filter((e) => e.start_ts < to && e.end_ts > from);
    route.fulfill({ json: { connected: true, writable: true, tz: fx.tz, synced_at: Date.parse(fx.now) / 1000, stale: false, events } });
  });
  await page.route(/\/calendar(\?.*)?$/, (route) => {
    const q = new URL(route.request().url()).searchParams;
    const v = q.get('v') ?? '';
    const d = q.get('d') ?? '';
    route.fulfill({ contentType: 'text/html', body: `<section id="calendar" data-view="${v}" data-date="${d}" data-writable="true" data-connected="true"></section>` });
  });
}

const browser = await chromium.launch({ channel: 'chromium' }).catch(() => chromium.launch());
async function open({ width = 1440, height = 900, dark = false, hash = '' } = {}) {
  const ctx = await browser.newContext({
    viewport: { width, height }, deviceScaleFactor: 2, locale: 'en-GB', timezoneId: 'Europe/Berlin',
    colorScheme: dark ? 'dark' : 'light',
  });
  const page = await ctx.newPage();
  await page.clock.setFixedTime(new Date(fx.now));
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  await intercept(page);
  await page.goto(`${base}/${hash}`);
  if (hash) await page.waitForSelector('#calendar .cal-body > *');
  return { page, ctx, errors };
}
const hash = (page) => page.evaluate(() => location.hash);
const press = async (page, keys) => { for (const k of keys) { await page.keyboard.press(k); await page.waitForTimeout(60); } };
const shot = (page, name, opts = {}) => page.screenshot({ path: `${out}${name}`, ...opts });

// 1. `g k` opens the week with today and the now-line; keys and hash; reload; `g a`; `c` in mail.
{
  const { page, ctx, errors } = await open();
  await page.waitForSelector('#list .thread-row, #list .empty');
  await press(page, ['g', 'k']);
  await page.waitForSelector('#calendar .cal-days');
  assert.equal(await hash(page), '#calendar?v=week&d=2026-12-08');
  assert.equal(await page.locator('.cal-dh.today').count(), 1);
  assert.equal(await page.locator('.cal-col.today .cal-now').count(), 1);
  assert.ok(await page.locator('[data-ev="evplan2"]').count());
  await page.waitForTimeout(200);
  await shot(page, 'week-1440-light.png');
  // overlap detail: 9 Dec, 08:30-12:00
  const col = page.locator('.cal-col[data-day="2026-12-09"]');
  const box = await col.boundingBox();
  const hour = box.height / 24;
  await shot(page, 'week-overlap-detail.png', { clip: { x: box.x - 70, y: box.y + hour * 9.5, width: box.width * 2 + 70, height: hour * 3.4 } });

  await press(page, ['d']);
  assert.equal(await hash(page), '#calendar?v=day&d=2026-12-08');
  await press(page, ['j']);
  assert.equal(await hash(page), '#calendar?v=day&d=2026-12-09');
  await page.waitForTimeout(150);
  await shot(page, 'day-1440-light.png');
  await press(page, ['k', 'm']);
  assert.equal(await hash(page), '#calendar?v=month&d=2026-12-08');
  await press(page, ['j']);
  assert.equal(await hash(page), '#calendar?v=month&d=2027-01-08');
  await press(page, ['t']);
  assert.equal(await hash(page), '#calendar?v=month&d=2026-12-08');
  await page.waitForTimeout(150);
  await shot(page, 'month-1440-light.png');
  // "+n more" on 18 Dec opens the day popover
  const more = page.locator('.cal-cell[data-day="2026-12-18"] ~ .cal-chips [data-more="2026-12-18"], [data-more="2026-12-18"]').first();
  await more.click();
  await page.waitForSelector('#cal-pop:popover-open .cal-pop-list');
  assert.ok((await page.locator('#cal-pop .cal-pop-list > *').count()) >= 12);
  await shot(page, 'month-more-popover.png');
  await press(page, ['Escape']);
  assert.equal(await page.locator('#cal-pop:popover-open').count(), 0);
  await press(page, ['w']);
  await page.reload();
  await page.waitForSelector('#calendar .cal-days');
  assert.equal(await hash(page), '#calendar?v=week&d=2026-12-08');
  // event popover: the invitation (RSVP buttons, guests)
  await page.locator('.cal-body [data-ev="evinvite"]').click();
  await page.waitForSelector('#cal-pop:popover-open [data-rsvp]');
  await shot(page, 'event-popover.png');
  await press(page, ['Escape', 'Escape']);
  // arrows / Tab select; Enter opens
  await press(page, ['Tab']);
  assert.equal(await page.locator('.cal-body .sel[data-ev]').count() >= 1, true);
  await press(page, ['Enter']);
  assert.equal(await page.locator('#cal-pop:popover-open').count(), 1);
  await press(page, ['Escape']);
  // `g a` leaves; `c` in a mail view composes
  await press(page, ['g', 'a']);
  await page.waitForFunction(() => location.hash === '#needs-answer');
  await page.waitForSelector('#list .thread-row, #list .empty');
  await press(page, ['c']);
  await page.waitForSelector('#app.has-pane #pane form, #app.has-pane #pane textarea');
  assert.deepEqual(errors, []);
  await ctx.close();
}

// 2. Dark
for (const [v, name] of [['week', 'week-1440-dark.png'], ['month', 'month-1440-dark.png']]) {
  const { page, ctx, errors } = await open({ dark: true, hash: `#calendar?v=${v}&d=2026-12-08` });
  await page.waitForTimeout(200);
  await shot(page, name);
  assert.deepEqual(errors, []);
  await ctx.close();
}

// 3. Phone: week becomes 3 days; month shows dots + the day's list.
{
  const { page, ctx } = await open({ width: 390, height: 844, hash: '#calendar?v=week&d=2026-12-09' });
  assert.equal(await hash(page), '#calendar?v=3day&d=2026-12-09');
  assert.equal(await page.locator('.cal-col[data-day]').count(), 3);
  await press(page, ['d']);
  await page.waitForTimeout(150);
  await shot(page, 'day-390-light.png');
  await press(page, ['m']);
  await page.locator('.cal-cell[data-day="2026-12-18"]').click();
  await page.waitForTimeout(150);
  assert.ok(await page.locator('.cal-month.compact .dots i').count());
  assert.ok((await page.locator('.cal-daylist [data-ev]').count()) >= 12);
  await shot(page, 'month-390-light.png');
  await ctx.close();
}

// 4. --ui-zoom steps: no horizontal overflow, toolbar on one row, popover inside the window.
for (const width of [1280, 1600, 2000]) {
  const { page, ctx } = await open({ width, height: 1000, hash: '#calendar?v=week&d=2026-12-18' });
  const m = await page.evaluate(() => {
    const l = document.getElementById('list');
    const bar = document.querySelector('.cal-bar');
    const kids = [...bar.children].filter((c) => c.offsetParent);
    const tops = new Set(kids.map((c) => { const r = c.getBoundingClientRect(); return Math.round((r.top + r.bottom) / 16); }));
    return { over: l.scrollWidth - l.clientWidth, rows: tops.size };
  });
  assert.ok(m.over <= 0, `overflow at ${width}: ${m.over}`);
  assert.ok(m.rows <= 2, `toolbar rows at ${width}`);
  await page.locator('.cal-body [data-ev="evnyc"]').first().click();
  const r = await page.locator('#cal-pop').boundingBox();
  assert.ok(r && r.x >= 0 && r.x + r.width <= width + 1, `popover inside at ${width}`);
  await ctx.close();
}

await browser.close();
console.log('calendar e2e: ok');
