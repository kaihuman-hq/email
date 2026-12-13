// Shared helpers for flow.mjs / shots.mjs (Playwright, iPhone 15 Pro, web export of the app).
import { chromium, devices } from 'playwright';

export const BASE = (process.argv[2] || 'http://127.0.0.1:8099/m/').replace(/\/?$/, '/');

export async function launch(scheme = 'light', extra = {}) {
  const browser = await chromium.launch();
  const ctx = await browser.newContext({ ...devices['iPhone 15 Pro'], colorScheme: scheme, deviceScaleFactor: 3, ...extra });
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
