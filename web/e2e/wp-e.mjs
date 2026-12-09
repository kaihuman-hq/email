// v20 WP-E acceptance + screenshots, against the mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/wp-e.mjs [base] [outDir]
import { chromium } from 'playwright';
import { mkdirSync } from 'node:fs';
import assert from 'node:assert/strict';

const base = process.argv[2] ?? 'http://127.0.0.1:8097';
const out = process.argv[3] ?? new URL('../../docs/design/v20/', import.meta.url).pathname;
mkdirSync(out, { recursive: true });
const b = await chromium.launch();
const mk = async (scheme = 'light') => {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: scheme, deviceScaleFactor: 1 });
  return [ctx, await ctx.newPage()];
};
const zoomOf = (p) => p.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--ui-zoom').trim());

// Settings page + zoom without reload, second context after reload.
for (const scheme of ['light', 'dark']) {
  const [ctx, p] = await mk(scheme);
  await p.goto(base + '/#settings');
  await p.waitForSelector('#settings select[data-pref=zoom]');
  await p.screenshot({ path: `${out}/e-settings${scheme === 'dark' ? '-dark' : ''}.png` });
  if (scheme === 'light') {
    const marker = await p.evaluate(() => { window.__m = 1; return 1; });
    await p.selectOption('select[data-pref=zoom]', '1.15');
    assert.equal(await zoomOf(p), '1.15');
    assert.equal(await p.evaluate(() => window.__m), marker, 'no reload');
    await p.waitForTimeout(300);
    const [ctx2, p2] = await mk();
    await p2.goto(base + '/');
    await p2.waitForTimeout(800);
    await p2.reload();
    assert.equal(await zoomOf(p2), '1.15');
    await ctx2.close();
    // keys off: `e` does nothing, Ctrl+K still opens the palette.
    await p.selectOption('select[data-pref=keys]', 'off');
    await p.goto(base + '/#needs-answer');
    await p.waitForSelector('#list .thread-row');
    const n = await p.locator('#list .thread-row').count();
    await p.locator('#list .thread-row .line').first().hover({ force: true });
    await p.keyboard.press('j'); await p.keyboard.press('e');
    await p.waitForTimeout(500);
    assert.equal(await p.locator('#list .thread-row').count(), n, 'e did nothing');
    await p.keyboard.press('Control+k');
    await p.waitForSelector('.palette');
    await p.keyboard.press('Escape');
    // restore
    await p.evaluate(() => fetch('/settings', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"zoom":"auto","keys":"on"}' }));
  }
  await ctx.close();
}

// Send check: "see attached" with no file.
for (const scheme of ['light', 'dark']) {
  const [ctx, p] = await mk(scheme);
  await p.goto(base + '/');
  await p.waitForSelector('#list .thread-row');
  await p.keyboard.press('c');
  await p.waitForSelector('#compose');
  await p.fill('input[name=to]', 'a@example.com');
  await p.fill('input[name=subject]', 'Report');
  await p.fill('textarea[name=body]', 'Hi, see attached.');
  await p.keyboard.press('Control+Enter');
  await p.waitForSelector('dialog.send-check[open]');
  await p.screenshot({ path: `${out}/e-send-check${scheme === 'dark' ? '-dark' : ''}.png` });
  if (scheme === 'light') {
    await p.keyboard.press('Escape');
    await p.waitForSelector('dialog.send-check', { state: 'detached' });
    assert.equal(await p.evaluate(() => document.activeElement?.getAttribute('name')), 'body');
    await p.keyboard.press('Control+Enter');
    await p.waitForSelector('dialog.send-check[open]');
    await p.keyboard.press('Enter');
    await p.waitForSelector('[data-island=undo-toast], .toast', { timeout: 5000 });
    // Bad address blocks.
    await p.keyboard.press('c');
    await p.waitForSelector('#compose');
    await p.fill('input[name=to]', 'nobody');
    await p.fill('textarea[name=body]', 'x');
    await p.keyboard.press('Control+Enter');
    await p.waitForSelector('input[name=to].field-bad');
    assert.equal(await p.locator('dialog.send-check').count(), 0);
  }
  await ctx.close();
}

// Manifest.
const [ctx, p] = await mk();
await p.goto(base + '/');
const m = await p.evaluate(async () => (await (await fetch(document.querySelector('link[rel=manifest]').href)).json()));
assert.equal(m.display, 'standalone');
await ctx.close();
await b.close();
console.log('wp-e ok');
