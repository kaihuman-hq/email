// Design audit runner for mock mode (docs/design/screens.md). Dev tool, not shipped.
// node design-check.mjs <url> [--width 390,1280] [--steps 'key:c;wait:#compose;click:.x'] [--max 20]
// `cascivo design check` has no --width and no pre-step, so this calls its API (check({width})).
// With --steps it opens the page in Playwright, runs the steps, saves the DOM (scripts removed,
// <base> to the server so CSS still loads) and checks that snapshot instead.
import { writeFileSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { check, formatCheck } from '@cascivo/design';
import { chromium } from 'playwright';

const argv = process.argv.slice(2);
const url = argv[0];
const opt = (n, d) => (argv.includes(n) ? argv[argv.indexOf(n) + 1] : d);
const widths = opt('--width', '390,1280').split(',').map(Number);
const steps = opt('--steps', '');
const max = Number(opt('--max', '20'));

async function snapshot(width) {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width, height: 900 }, reducedMotion: 'reduce' });
  await page.goto(url, { waitUntil: 'networkidle' });
  for (const s of steps.split(';').filter(Boolean)) {
    const [kind, ...rest] = s.split(':');
    const arg = rest.join(':');
    if (kind === 'key') await page.keyboard.press(arg);
    else if (kind === 'type') await page.keyboard.type(arg);
    else if (kind === 'click') await page.click(arg);
    else if (kind === 'wait') await page.waitForSelector(arg, { state: 'visible', timeout: 8000 });
    else if (kind === 'ms') await page.waitForTimeout(Number(arg));
    else throw new Error(`unknown step ${kind}`);
    await page.waitForTimeout(150);
  }
  // An open preview can keep the network busy: do not fail on it.
  await page.waitForLoadState('networkidle', { timeout: 3000 }).catch(() => {});
  const origin = new URL(url).origin + '/';
  const html = await page.evaluate(async (origin) => {
    const d = document.documentElement.cloneNode(true);
    // Inline same-origin stylesheets: a file:// snapshot cannot read cross-origin `cssRules`, so
    // the check would miss the page's own `:root` tokens (every token rule would misfire).
    for (const l of d.querySelectorAll('link[rel=stylesheet][href]')) {
      const r = await fetch(l.href).catch(() => null);
      if (!r?.ok) continue;
      const s = document.createElement('style');
      s.textContent = await r.text();
      l.replaceWith(s);
    }
    d.querySelectorAll('script').forEach((s) => s.remove());
    // A file:// snapshot cannot load `crossorigin` stylesheets (no CORS header): drop the attribute.
    d.querySelectorAll('[crossorigin]').forEach((e) => e.removeAttribute('crossorigin'));
    const b = document.createElement('base');
    b.href = origin;
    d.querySelector('head').prepend(b);
    return '<!doctype html>\n' + d.outerHTML;
  }, origin);
  await browser.close();
  const file = join(mkdtempSync(join(tmpdir(), 'design-')), 'snap.html');
  writeFileSync(file, html);
  return file;
}

for (const width of widths) {
  const target = steps ? await snapshot(width) : url;
  const r = await check(target, { width, design: 'DESIGN.md' });
  console.log(`@${width} ` + formatCheck(r, max));
}
