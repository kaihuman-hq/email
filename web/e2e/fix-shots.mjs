// fix WP-5: screenshots of list / thread / compose / settings. Against the mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 target/release/examples/demo
//   node web/e2e/fix-shots.mjs <outDir> <mode: normal|forced> [base]
// normal = light + dark (CSS before/after comparison); forced = forcedColors: 'active'.
import { chromium } from 'playwright';
import { mkdirSync } from 'node:fs';
const out = process.argv[2]; const mode = process.argv[3] ?? 'normal';
const base = process.argv[4] ?? 'http://127.0.0.1:8097';
mkdirSync(out, { recursive: true });
const b = await chromium.launch();
const variants = mode === 'forced' ? [['forced', { forcedColors: 'active', colorScheme: 'light' }]]
  : [['light', { colorScheme: 'light' }], ['dark', { colorScheme: 'dark' }]];
const screens = [
  ['list', '/#needs-answer', async (p) => { await p.waitForSelector('#list .thread-row'); await p.keyboard.press('j'); await p.keyboard.press('x'); }],
  ['thread', '/#needs-answer', async (p) => { await p.waitForSelector('#list .thread-row'); await p.keyboard.press('j'); await p.keyboard.press('Enter'); await p.waitForSelector('article.thread'); await p.waitForTimeout(400); }],
  ['compose', '/#needs-answer', async (p) => { await p.waitForSelector('#list .thread-row'); await p.keyboard.press('c'); await p.waitForSelector('form#compose'); await p.waitForTimeout(300); }],
  ['settings', '/settings', async (p) => { await p.waitForTimeout(400); }],
];
for (const [vn, opts] of variants) {
  for (const [name, url, run] of screens) {
    const ctx = await b.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1, reducedMotion: 'reduce', ...opts });
    const p = await ctx.newPage();
    await p.goto(base + url);
    if (name !== 'settings') await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
    await run(p);
    await p.waitForTimeout(300);
    await p.screenshot({ path: `${out}/${name}-${vn}.png` });
    await ctx.close();
  }
}
await b.close();
