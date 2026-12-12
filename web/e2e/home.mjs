// Home view against a fresh mock demo:
//   DEMO_MOCK=1 cargo run -p email-server --example demo
//   node web/e2e/home.mjs [base] [--shots]
// Checks: sidebar entry, `g b`, heat map cells + tooltip, report toggle, arrival ranges (and the
// remembered range after reload), rule expand + thread link, phone width without page scroll.
// --shots writes docs/design/home/*.png (deviceScaleFactor 2), light + dark.
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8099';
const shots = process.argv.includes('--shots');
const dir = new URL('../../docs/design/home/', import.meta.url).pathname;
const b = await chromium.launch();
const fail = [];
const check = (name, ok, info = '') => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${name} ${ok ? '' : info}`); if (!ok) fail.push(name); };
const shot = async (p, name, opts = {}) => { if (shots) await p.screenshot({ path: `${dir}${name}.png`, ...opts }); };

async function page(theme, viewport) {
  const ctx = await b.newContext({ viewport, colorScheme: theme, deviceScaleFactor: shots ? 2 : 1 });
  await ctx.addInitScript((t) => { try { localStorage.setItem('theme', t); } catch { /* */ } }, theme);
  const p = await ctx.newPage();
  p.__theme = theme;
  p.on('pageerror', (e) => fail.push(`pageerror ${e.message}`));
  return p;
}
const ready = async (p) => {
  await p.waitForSelector('#list .home .hm .hc');
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await p.waitForTimeout(700);
  // Server prefs can override the stored theme: pin the one under test.
  await p.evaluate((t) => document.documentElement.setAttribute('data-theme', t), p.__theme);
};

for (const theme of ['light', 'dark']) {
  const p = await page(theme, { width: 1440, height: 1000 });
  await p.goto(`${base}/#needs-answer`);
  await p.waitForSelector('#list .thread-row');
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  if (theme === 'light') {
    check('sidebar entry first in Views', await p.evaluate(() => document.querySelector('#sidebar nav[aria-label=Views] a')?.getAttribute('href') === '#home'));
    await p.locator('#threads').focus();
    await p.keyboard.press('g');
    await p.keyboard.press('b');
    await p.waitForSelector('#list .home', { timeout: 5000 }).catch(() => undefined);
    check('g b opens Home', await p.locator('#list .home').count() === 1);
  } else {
    await p.goto(`${base}/#home`);
  }
  await ready(p);
  check(`${theme}: 53 weeks of cells`, (await p.locator('.hm .hc').count()) >= 365);
  check(`${theme}: heat has mail`, (await p.locator('.hm .hc.l4').count()) > 0);
  if (shots) {
    const h = await p.evaluate(() => document.querySelector('#list').scrollHeight + 120);
    await p.setViewportSize({ width: 1440, height: h });
    await p.waitForTimeout(200);
    await shot(p, `home-${theme}`);
    await p.setViewportSize({ width: 1440, height: 1000 });
  }
  await shot(p, `home-top-${theme}`);

  // Tooltip on a heat cell.
  const cell = p.locator('.hm .hc.l4').first();
  await cell.hover();
  await p.waitForTimeout(150);
  const tip = await p.locator('.home-tip').textContent().catch(() => '');
  check(`${theme}: tooltip names count and day`, /emails? · \w{3} \d+ \w{3} \d{4}/.test(tip ?? ''), tip);
  if (theme === 'light') await shot(p, 'heat-tooltip-light', { clip: await p.locator('.home-heat').boundingBox() });

  // Report toggle.
  const yHero = await p.locator('.rep-panel[data-range=y] .hero-v').textContent();
  await p.locator('.home-report label:has(input[value=w])').click();
  const wVisible = await p.locator('.rep-panel[data-range=w]').isVisible();
  const yHidden = !(await p.locator('.rep-panel[data-range=y]').isVisible());
  check(`${theme}: report switches to 7 days`, wVisible && yHidden, `${wVisible} ${yHidden}`);
  check(`${theme}: 7 days >= yesterday`, Number((await p.locator('.rep-panel[data-range=w] .hero-v').textContent()).replace(/,/g, '')) >= Number(yHero.replace(/,/g, '')));
  await p.locator('.rep-panel[data-range=w] .snd-all summary').click().catch(() => undefined);
  if (theme === 'light') await shot(p, 'report-week-all-light', { clip: await p.locator('.home-report').boundingBox() });
  await p.locator('.home-report label:has(input[value=y])').click();

  // Arrival ranges.
  for (const r of ['24h', '7d', '4w']) {
    await p.locator(`.home-arrivals label:has(input[value='${r}'])`).click();
    const n = await p.locator(`.ar-panel[data-range='${r}'] .ar-col`).count();
    check(`${theme}: ${r} bars`, n === { '24h': 24, '7d': 7, '4w': 28 }[r] && await p.locator(`.ar-panel[data-range='${r}']`).isVisible(), String(n));
    if (theme === 'light' || r === '24h') {
      await p.locator(`.ar-panel[data-range='${r}'] .ar-col`).last().hover();
      await p.waitForTimeout(100);
      await shot(p, `arrivals-${r}-${theme}`, { clip: await p.locator('.home-arrivals').boundingBox() });
    }
  }
  if (theme === 'light') {
    await p.reload();
    await ready(p);
    check('range remembered after reload', await p.locator(".home-arrivals input[value='4w']").isChecked());
    await p.locator(".home-arrivals label:has(input[value='24h'])").click();
  }

  // Rules: expand the first, open a thread.
  await p.locator('.hr-rule summary').first().click();
  check(`${theme}: rule shows its runs`, (await p.locator('.hr-rule[open] .runs li').count()) > 0);
  await p.locator('.home-rules').scrollIntoViewIfNeeded();
  await shot(p, `rules-${theme}`, { clip: await p.locator('.home-rules').boundingBox() });
  if (theme === 'light') {
    await p.locator('.hr-rule[open] .run-subj').first().click();
    await p.waitForSelector('#pane .thread', { timeout: 5000 }).catch(() => undefined);
    check('run opens the thread', (await p.locator('#pane .thread').count()) === 1);
  }
  await p.context().close();
}

// Phone.
for (const theme of ['light', 'dark']) {
  const p = await page(theme, { width: 390, height: 844 });
  await p.goto(`${base}/#home`);
  await ready(p);
  const over = await p.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  check(`${theme}: phone has no page scroll sideways`, over <= 0, String(over));
  check(`${theme}: phone heat map starts at today`, await p.evaluate(() => { const s = document.querySelector('.hm-scroll'); return s.scrollLeft + s.clientWidth >= s.scrollWidth - 2; }));
  await shot(p, `home-phone-${theme}`);
  await p.context().close();
}

await b.close();
console.log(fail.length ? `\n${fail.length} failed: ${fail.join(', ')}` : '\nall passed');
process.exit(fail.length ? 1 : 0);
