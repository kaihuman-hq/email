// v21 WP-D phone acceptance, against the mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/v21-d-phone.mjs [base]
// iPhone 14 (Chromium with the device's viewport, touch and scale): FAB opens compose; no form text under
// 16px on compose, search, settings; no visible control under 44px on list, thread, Screener; the More
// sheet reaches Today / Overview, To do, Calendar, Settings and a label; a swipe right = Done + undo toast.
// Screens (light + dark) go to docs/design/v21/d-*.png.
import { chromium, devices } from 'playwright';
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const base = process.argv[2] ?? 'http://127.0.0.1:8097';
const shots = fileURLToPath(new URL('../../docs/design/v21/', import.meta.url));
mkdirSync(shots, { recursive: true });
const b = await chromium.launch();
const failures = [];
const check = (name, fn) => { try { fn(); console.log(`ok   ${name}`); } catch (e) { failures.push(name); console.log(`FAIL ${name}\n${e.message}`); } };

async function open(device, scheme, hash = '') {
  const { defaultBrowserType: _, ...dev } = devices[device];
  const ctx = await b.newContext({ ...dev, colorScheme: scheme });
  const p = await ctx.newPage();
  await p.goto(`${base}/${hash}`);
  await p.waitForSelector('#list .thread-row, #list .screener, #list .quad, #list h1, #list section');
  await p.waitForTimeout(500);
  return { ctx, p };
}
const tap = async (p, sel) => { await p.locator(sel).first().tap(); await p.waitForTimeout(400); };

// Form text under 16px (iOS zooms into those on focus).
const smallInputs = (p, scope) => p.evaluate((scope) => [...document.querySelectorAll(`${scope} :is(input, select, textarea)`)]
  .filter((el) => el.getClientRects().length && getComputedStyle(el).visibility !== 'hidden' && !['hidden', 'checkbox', 'radio', 'file'].includes(el.type))
  .map((el) => ({ el: el.id ? `#${el.id}` : `${el.tagName.toLowerCase()}[name=${el.name}]`, fs: parseFloat(getComputedStyle(el).fontSize) }))
  .filter((x) => x.fs < 16), scope);

// Visible controls smaller than 44px in either dimension (inline links in message bodies excluded).
const smallTargets = (p) => p.evaluate(() => {
  const sel = 'button, a[href], a[hx-get], input:not([type=hidden]), select, textarea, [role=button], summary';
  const name = (el) => {
    const cls = [...el.classList].slice(0, 2).map((c) => `.${c}`).join('');
    const act = el.dataset.act ? `[data-act=${el.dataset.act}]` : el.getAttribute('aria-label') ? `[aria-label="${el.getAttribute('aria-label')}"]` : '';
    const host = el.closest('[id]');
    return `${host ? `#${host.id} ` : ''}${el.tagName.toLowerCase()}${el.id ? `#${el.id}` : ''}${cls}${act} "${(el.textContent ?? '').trim().slice(0, 24)}"`;
  };
  return [...document.querySelectorAll(sel)].filter((el) => {
    // Calendar events are sized by their duration (content, like links in a mail body), not controls.
    if (el.closest('[inert], [hidden], dialog:not([open]), .body-text, .skip, template, .cal-ev, .cal-allday')) return false;
    const cs = getComputedStyle(el);
    if (cs.visibility === 'hidden' || cs.display === 'none' || el.getClientRects().length === 0) return false;
    if (el.type === 'checkbox' || el.type === 'radio') {
      // A box inside a 44px label is fine.
      const l = el.closest('label');
      if (l) { const r = l.getBoundingClientRect(); return Math.min(r.width, r.height) < 44; }
    }
    const r = el.getBoundingClientRect();
    if (!r.width || !r.height) return false;
    return Math.round(r.width) < 44 || Math.round(r.height) < 44;
  }).map((el) => { const r = el.getBoundingClientRect(); return `${name(el)} ${Math.round(r.width)}x${Math.round(r.height)}`; });
});

// Touch swipe through CDP (Chromium turns it into pointer events of type "touch").
async function swipe(p, row, frac, { steps = 12, shot } = {}) {
  const box = await row.boundingBox();
  const cdp = await p.context().newCDPSession(p);
  const y = box.y + box.height / 2;
  const x0 = box.x + 40;
  const pt = (x) => [{ x, y, id: 1, radiusX: 4, radiusY: 4, force: 1 }];
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: pt(x0) });
  for (let i = 1; i <= steps; i++) {
    await cdp.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: pt(x0 + (box.width * frac * i) / steps) });
    await p.waitForTimeout(16);
    if (shot && i === Math.round(steps / 2)) await p.screenshot({ path: shot }); // mid-swipe
  }
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await cdp.detach();
}

for (const scheme of ['light', 'dark']) {
  const sfx = scheme === 'dark' ? '-dark' : '';
  const asserting = scheme === 'light';
  const { ctx, p } = await open('iPhone 14', scheme);
  await p.screenshot({ path: `${shots}d-phone-list${sfx}.png` });

  if (asserting) {
    const list = await smallTargets(p);
    check('list: no control under 44px', () => assert.deepEqual(list, []));
    const q = await smallInputs(p, '#bar');
    check('search: form text at least 16px', () => assert.deepEqual(q, []));
    const tabs = await p.$$eval('#tabbar .tab-label', (ls) => ls.map((l) => l.textContent));
    check('tab bar: Screener, Needs answer, Overview, Feed, More', () => assert.deepEqual(tabs, ['Screener', 'Needs answer', 'Overview', 'Feed', 'More']));
    const cur = await p.getAttribute('#tabbar [data-tab="needs-answer"]', 'aria-current');
    check('tab bar: current list marked', () => assert.equal(cur, 'page'));
    const hints = await p.$eval('#hints', (h) => getComputedStyle(h).display);
    check('no key hints on touch', () => assert.equal(hints, 'none'));
  }

  // Swipe right on an ordinary row: Done, undo toast.
  const row = p.locator('#threads > li:not(.stack) > .thread-row[data-thrid]').first();
  const id = await row.getAttribute('data-thrid');
  await swipe(p, row, 0.6, { shot: `${shots}d-phone-swipe${sfx}.png` });
  await p.waitForTimeout(900);
  if (asserting) {
    const gone = await p.locator(`#list .thread-row[data-thrid="${id}"]`).count();
    const toast = await p.locator('#toast-root .toast').filter({ hasText: 'moved to Done' }).isVisible().catch(() => false);
    const undo = await p.locator('#toast-root .toast button').isVisible().catch(() => false);
    check('swipe right: row gone', () => assert.equal(gone, 0));
    check('swipe right: undo toast', () => assert.ok(toast && undo, 'toast with Undo visible'));
    // A short slow drag springs back.
    const r2 = p.locator('#threads > li:not(.stack) > .thread-row[data-thrid]').first();
    const id2 = await r2.getAttribute('data-thrid');
    await swipe(p, r2, 0.15, { steps: 20 });
    await p.waitForTimeout(500);
    const kept = await p.locator(`#list .thread-row[data-thrid="${id2}"]`).count();
    const shifted = await r2.evaluate((r) => r.classList.contains('swiping') || !!r.style.getPropertyValue('--dx'));
    check('short swipe: springs back', () => { assert.equal(kept, 1); assert.equal(shifted, false); });
    await p.waitForTimeout(8500); // toast gone
  }

  // More sheet.
  await tap(p, '#tabbar [data-tab="more"]');
  await p.screenshot({ path: `${shots}d-phone-more${sfx}.png` });
  if (asserting) {
    const reach = await p.evaluate(() => {
      const vis = (el) => !!el && el.getClientRects().length > 0 && getComputedStyle(el).visibility !== 'hidden';
      const link = (re) => [...document.querySelectorAll('#sidebar.sheet a')].find((a) => re.test(a.textContent ?? '') && vis(a));
      return {
        today: !!link(/^\s*(Today|Overview)/), todo: !!link(/^\s*To do/), calendar: !!link(/^\s*Calendar/),
        settings: !!link(/^\s*Settings/), security: !!link(/^\s*Security/), label: vis(document.querySelector('#sidebar.sheet .label-link')),
      };
    });
    check('More sheet reaches Today/Overview, To do, Calendar, Settings, Security, a label', () => assert.deepEqual(reach, { today: true, todo: true, calendar: true, settings: true, security: true, label: true }));
    const sheetSmall = await smallTargets(p);
    check('More sheet: no control under 44px', () => assert.deepEqual(sheetSmall.filter((s) => s.startsWith('#sidebar')), []));
    await p.locator('#sheet-backdrop').tap({ position: { x: 40, y: 40 } }); // above the sheet
    await p.waitForTimeout(300);
    const closed = await p.$eval('#sidebar', (s) => !s.classList.contains('sheet'));
    check('More sheet: closed after backdrop tap', () => assert.ok(closed));
    await tap(p, '#tabbar [data-tab="more"]');
    await p.keyboard.press('Escape');
    const esc = await p.$eval('#sidebar', (s) => !s.classList.contains('sheet'));
    check('More sheet: Esc closes it', () => assert.ok(esc));
    // Settings through the sheet: closes on navigation; its form text is 16px or more.
    await tap(p, '#tabbar [data-tab="more"]');
    await tap(p, '#sidebar.sheet a.settings-link');
    await p.waitForSelector('#list form, #list input, #list select');
    const navClosed = await p.$eval('#sidebar', (s) => !s.classList.contains('sheet'));
    check('More sheet: closes on navigation', () => assert.ok(navClosed));
    const set = await smallInputs(p, '#list');
    check('settings: form text at least 16px', () => assert.deepEqual(set, []));
    await tap(p, '#tabbar [data-tab="needs-answer"]');
    await p.waitForSelector('#threads .thread-row');
  } else {
    await p.keyboard.press('Escape');
  }

  // Compose through the FAB.
  await tap(p, '#fab');
  await p.waitForSelector('#pane textarea', { timeout: 5000 }).catch(() => {});
  const composed = await p.locator('#pane textarea').count();
  if (asserting) check('FAB opens compose', () => assert.ok(composed > 0));
  await p.screenshot({ path: `${shots}d-phone-compose${sfx}.png` });
  if (asserting) {
    const c = await smallInputs(p, '#pane');
    check('compose: form text at least 16px', () => assert.deepEqual(c, []));
  }
  await ctx.close();

  if (asserting) {
    // A thread and the Screener.
    const t = await open('iPhone 14', scheme);
    await t.p.locator('#threads > li:not(.stack) > .thread-row[data-thrid] a.line').first().tap();
    await t.p.waitForSelector('#pane article.thread');
    await t.p.waitForTimeout(600);
    const thread = await smallTargets(t.p);
    check('thread: no control under 44px', () => assert.deepEqual(thread, []));
    await t.ctx.close();
    const s = await open('iPhone 14', scheme, '#screener');
    await s.p.waitForSelector('#list .screener');
    const scr = await smallTargets(s.p);
    check('Screener: no control under 44px', () => assert.deepEqual(scr, []));
    await s.ctx.close();
    for (const [name, hash, sel] of [['categories', '#categories', '#list .cats, #list [data-view], #list h1'], ['calendar', '#calendar', '#calendar .cal-body > *']]) {
      const v = await open('iPhone 14', scheme, hash).catch(() => null);
      if (!v) { check(`${name}: opens`, () => assert.fail('no list content')); continue; }
      await v.p.waitForSelector(sel).catch(() => {});
      await v.p.waitForTimeout(800);
      const small = await smallTargets(v.p);
      check(`${name}: no control under 44px`, () => assert.deepEqual(small, []));
      await v.ctx.close();
    }
  }

  const tab = await open('iPad Mini', scheme);
  await tab.p.screenshot({ path: `${shots}d-tablet-list${sfx}.png` });
  await tab.ctx.close();
}

await b.close();
if (failures.length) { console.log(`\n${failures.length} failed: ${failures.join('; ')}`); process.exit(1); }
console.log('\nall phone checks passed');
