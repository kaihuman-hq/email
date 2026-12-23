// Shared helpers for flow.mjs / shots.mjs (Playwright, iPhone 15 Pro, web export of the app).
import { chromium, devices } from 'playwright';

export const BASE = (process.argv.slice(2).find((a) => !a.startsWith('--')) || 'http://127.0.0.1:8099/m/').replace(/\/?$/, '/');

export async function launch(scheme = 'light', extra = {}) {
  // HEADED=1 (under xvfb-run) shows PDFs: headless Chromium has no PDF viewer.
  const browser = await chromium.launch({ headless: !process.env.HEADED, args: ['--hide-scrollbars'] });
  const ctx = await browser.newContext({ ...devices['iPhone 15 Pro'], colorScheme: scheme, deviceScaleFactor: 3, timezoneId: 'Europe/Berlin', locale: 'en-GB', ...extra });
  const page = await ctx.newPage();
  page.on('pageerror', (e) => console.log('pageerror', e.message));
  return { browser, ctx, page };
}

export const url = (path = '', q = '') => `${BASE}${path}${path.includes('?') ? '&' : '?'}frame=1${q}`;

/** Pair against the mock demo (any code works there). */
export async function pairMock(page) {
  await page.goto(url('pair'));
  await page.getByText('Connect to my server').click();
  await page.getByPlaceholder('mail.example.com').fill(new URL(BASE).origin);
  await page.getByText('Continue', { exact: true }).click();
  await page.getByPlaceholder('ABCD1234').fill('ABCD1234');
  await page.getByText('Connect', { exact: true }).click();
  await page.waitForURL(/today/);
  await page.waitForTimeout(800);
}

export async function touch(page, type, x, y, id = 0) {
  const s = await page.context().newCDPSession(page);
  await s.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x, y, id }] });
  return s;
}

/** Drag from (x0,y) to (x1,y) with touches; stop=true keeps the finger down (mid-gesture shot). */
export async function drag(page, x0, y, x1, stop = false) {
  const s = await page.context().newCDPSession(page);
  const pt = (x) => [{ x, y, id: 0 }];
  await s.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: pt(x0) });
  const n = 12;
  for (let i = 1; i <= n; i++) {
    await s.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: pt(x0 + ((x1 - x0) * i) / n) });
    await page.waitForTimeout(16);
  }
  if (!stop) await s.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  return s;
}
export const release = (s) => s.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });

/** Move a held finger back to x slowly (no flick) and lift it: cancels a swipe. */
export async function cancelTo(page, s, y, x, from = 330) {
  for (let i = 1; i <= 10; i++) {
    await s.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x: from + ((x - from) * i) / 10, y, id: 0 }] });
    await page.waitForTimeout(40);
  }
  await page.waitForTimeout(300);
  await s.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
}

/** Bring a mock demo to inbox zero through /api/v1 (screenshots of the empty Today). */
export async function toZero(base) {
  const api = `${new URL(base).origin}/api/v1`;
  const call = async (path, body) => (await fetch(api + path, {
    method: body ? 'POST' : 'GET', headers: { Authorization: 'Bearer mock', 'Content-Type': 'application/json' }, body: body && JSON.stringify(body),
  })).json();
  for (let pass = 0; pass < 3; pass++) {
    const ops = [];
    for (const view of ['needs-answer', 'waiting', 'todos', 'snoozed', 'set-aside']) {
      const ids = [];
      for (const i of (await call(`/list/${view}`)).items) {
        if (i.t === 'thread') ids.push(i.id); else ops.push({ op: 'stack_done', key: i.key, from: view });
      }
      if (ids.length) ops.push({ op: 'done', ids });
    }
    for (const s of (await call('/screener')).senders) ops.push({ op: 'screen', addr: s.addr, decision: 'allow' });
    if (ops.length) await call('/actions', { ops });
    if ((await call('/home')).open === 0) return true;
  }
  return false;
}
