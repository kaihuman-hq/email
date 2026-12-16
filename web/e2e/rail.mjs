// Agenda rail collapse against a fresh mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/rail.mjs [base] [--shots]
// Widths are CSS px (--ui-zoom 1 by default). Default collapsed (48px strip; open 280, brand desktop chrome, agenda hidden), expand by the button, reload keeps it open (no
// flash: data-rail is set before paint), collapse again, palette "Toggle agenda sidebar".
// --shots writes docs/design/layout/rail-{collapsed,expanded,expanded-dark}.png.
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const shots = process.argv.includes('--shots');
const b = await chromium.launch();
const fail = [];
const check = (name, ok, info = '') => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${name} ${ok ? '' : info}`); if (!ok) fail.push(name); };

const ctx = await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: shots ? 2 : 1 });
const p = await ctx.newPage();
const ready = async () => {
  await p.waitForSelector('#list .thread-row');
  await p.waitForSelector('#agenda .agenda', { state: 'attached' });
  await p.waitForFunction(() => document.getElementById('rail-toggle')?.title !== '', null, { timeout: 5000 });
  await p.waitForTimeout(600);
};
const state = () => p.evaluate(() => {
  const r = document.getElementById('rail');
  const t = document.getElementById('rail-toggle');
  return {
    width: Math.round(r.getBoundingClientRect().width),
    agenda: getComputedStyle(document.getElementById('agenda')).display,
    expanded: t.getAttribute('aria-expanded'),
    controls: t.getAttribute('aria-controls'),
    title: t.title,
    attr: document.documentElement.getAttribute('data-rail'),
  };
});

await p.goto(`${base}/#needs-answer`);
await ready();
let s = await state();
check('default collapsed strip', s.width >= 44 && s.width <= 52 && s.agenda === 'none', JSON.stringify(s));
check('button a11y collapsed', s.expanded === 'false' && s.controls === 'agenda' && s.title === 'Show next 7 days', JSON.stringify(s));
if (shots) await p.screenshot({ path: 'docs/design/layout/rail-collapsed.png' });

await p.click('#rail-toggle');
s = await state();
check('expand by button', s.width >= 280 && s.width <= 290 && s.agenda !== 'none' && s.expanded === 'true' && s.title === 'Hide next 7 days', JSON.stringify(s));
if (shots) await p.screenshot({ path: 'docs/design/layout/rail-expanded.png' });

await p.reload();
const early = await p.evaluate(() => document.documentElement.getAttribute('data-rail'));
check('open before first paint', early === 'open', String(early));
await ready();
s = await state();
check('reload keeps it open', s.width >= 280 && s.width <= 290 && s.expanded === 'true', JSON.stringify(s));
if (shots) {
  await p.evaluate(() => { document.documentElement.setAttribute('data-theme', 'dark'); });
  await p.waitForTimeout(200);
  await p.screenshot({ path: 'docs/design/layout/rail-expanded-dark.png' });
  await p.evaluate(() => { document.documentElement.setAttribute('data-theme', 'light'); });
}

await p.click('#rail-toggle');
s = await state();
check('collapse by button', s.width <= 52 && s.agenda === 'none' && s.expanded === 'false', JSON.stringify(s));

await p.keyboard.press('Control+k');
await p.keyboard.type('Toggle agenda sidebar');
await p.waitForTimeout(300);
await p.keyboard.press('Enter');
await p.waitForTimeout(300);
s = await state();
check('palette toggles', s.width >= 280 && s.width <= 290 && s.expanded === 'true', JSON.stringify(s));
await p.reload();
await ready();
check('palette choice persists', (await state()).width >= 280);

const phone = await b.newPage({ viewport: { width: 390, height: 844 } });
await phone.goto(`${base}/#needs-answer`);
await phone.waitForSelector('#list .thread-row');
check('phone: rail hidden', await phone.evaluate(() => getComputedStyle(document.getElementById('rail')).display === 'none'));

await b.close();
console.log(fail.length ? `${fail.length} FAILED` : 'all passed');
process.exit(fail.length ? 1 : 0);
