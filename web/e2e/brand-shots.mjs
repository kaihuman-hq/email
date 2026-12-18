// Brand desktop screenshots for the owner (kaihuman-hq/brand desktop guide), light + dark, 1440x900 at 2x.
//   DEMO_MOCK=1 cargo run -p email-server --example demo                                  # base, :8099
//   DEMO_MOCK=1 DEMO_EMPTY=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo   # inbox zero
//   node web/e2e/brand-shots.mjs [base] [zeroBase] [--out=docs/design/desktop-brand] [--only=overview,overview-records]
// Writes <name>-light.png / <name>-dark.png; list in docs/design/desktop-brand/README.md.
import { createRequire } from 'module';
import { existsSync, mkdirSync } from 'fs';
const { chromium } = createRequire(import.meta.url)('playwright');

const args = process.argv.slice(2).filter((a) => !a.startsWith('--'));
const base = args[0] ?? 'http://127.0.0.1:8099';
const zeroBase = args[1] ?? 'http://127.0.0.1:8097';
const out = (process.argv.find((a) => a.startsWith('--out=')) ?? '--out=docs/design/desktop-brand').slice(6);
mkdirSync(out, { recursive: true });

const wait = (p, ms = 500) => p.waitForTimeout(ms);
const open = (p) => p.locator('#threads li', { hasText: 'Contract draft v3' }).first().click();
const ready = async (p, url) => {
  await p.goto(url);
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached', timeout: 15000 }).catch(() => {});
  await wait(p, 1200);
};

// name, url (hash), steps; `phone` = 390x844 touch.
const shots = [
  ['inbox', '/', async () => {}],
  ['cursor-hover', '/', async (p) => {
    for (const k of ['j', 'j', 'j', 'j']) await p.keyboard.press(k);
    await p.locator('#threads > li', { hasText: 'Contract draft v3' }).first().hover();
  }],
  ['stack-open', '/', async (p) => { await p.keyboard.press('Enter'); }],
  ['reader', '/', async (p) => { await open(p); }],
  ['inline-reply', '/', async (p) => { await open(p); await wait(p, 600); await p.keyboard.press('r'); }],
  ['compose', '/', async (p) => { await p.keyboard.press('c'); }],
  ['palette', '/', async (p) => { await p.keyboard.press('Control+k'); }],
  ['settings', '/#settings', async () => {}],
  ['home', '/#home', async () => {}],
  // Overview: Needs answer, Waiting, Feed | Records card, To do; `\\` shows the Records tab.
  ['overview', '/#overview', async () => {}],
  ['overview-records', '/#overview', async (p) => { await p.keyboard.press('Backslash'); }],
  ['today', '/#today', async () => {}],
  ['zero', '/', async () => {}, { zero: true }],
  ['calendar', '/#calendar', async () => {}],
  ['phone-list', '/', async () => {}, { phone: true }],
  // Compose redesign (docs/plans/compose-plan.md): `--only=compose-reply,...` -> docs/design/compose/.
  ['compose-reply', '/', async (p) => { await full(p, 'r'); }],
  ['compose-reply-all', '/', async (p) => { await full(p, 'a'); }],
  ['compose-forward', '/', async (p) => { await open(p); await wait(p, 600); await p.keyboard.press('Shift+F'); await formIn(p); }],
  ['compose-new', '/', async (p) => {
    await p.keyboard.press('c'); await formIn(p);
    await p.locator('#compose input[name=to]').pressSequentially('maya@acme.example, ', { delay: 10 });
    await p.locator('#compose input[name=subject]').fill('Launch notes for Thursday');
    await p.locator('#compose textarea[name=body]').fill('Hi Maya,\n\nHere are the launch notes for Thursday. Could you check the timeline section before noon?\n\nThanks!');
  }],
  ['compose-inline', '/', async (p) => {
    await open(p); await wait(p, 600); await p.keyboard.press('r'); await formIn(p);
    await p.locator('#compose textarea[name=body]').pressSequentially('Thanks, v3 looks good. One question on clause 4: ', { delay: 5 });
  }],
  ['compose-details', '/', async (p) => {
    await full(p, 'r');
    // An empty Cc / Bcc row folds away on blur: fill each one before opening the next.
    for (const [k, v] of [['cc', 'legal@acme.example, '], ['bcc', 'archive@example.com, ']]) {
      await p.locator(`#compose [data-cx-show=${k}]`).click();
      await p.locator(`#compose input[name=${k}]`).pressSequentially(v, { delay: 10 });
    }
    await p.locator('#compose [data-attach-input]').setInputFiles({ name: 'contract-v3-comments.pdf', mimeType: 'application/pdf', buffer: Buffer.alloc(184_000, 37) });
    await wait(p, 900);
    await p.locator('#compose textarea[name=body]').click();
  }],
  ['compose-phone', '/', async (p) => {
    await p.locator('#threads li', { hasText: 'Contract draft v3' }).first().tap(); await wait(p, 900);
    await p.keyboard.press('r'); await formIn(p);
  }, { phone: true }],
  ['compose-phone-full', '/', async (p) => {
    await p.locator('#threads li', { hasText: 'Contract draft v3' }).first().tap(); await wait(p, 900);
    await p.keyboard.press('r'); await formIn(p);
    await p.locator('#compose [data-full-editor]').tap(); await wait(p, 600); await formIn(p);
  }, { phone: true }],
];

/** Reply form in `#pane` (full editor): `r` / `a` open it under the thread, "Full editor" moves it. */
async function full(p, key) {
  await open(p); await wait(p, 600); await p.keyboard.press(key); await formIn(p);
  await p.locator('#compose [data-full-editor]').click(); await wait(p, 600); await formIn(p);
}
async function formIn(p) { await p.waitForSelector('#compose', { timeout: 8000 }); await wait(p, 500); }

const only = process.argv.find((a) => a.startsWith('--only='))?.slice(7).split(',');

const b = await chromium.launch();
let n = 0;
for (const [name, path, steps, opt = {}] of shots) {
  if (only && !only.includes(name)) continue;
  for (const theme of ['light', 'dark']) {
    const ctx = await b.newContext({
      viewport: opt.phone ? { width: 390, height: 844 } : { width: 1440, height: 900 },
      deviceScaleFactor: opt.phone ? 3 : 2, isMobile: !!opt.phone, hasTouch: !!opt.phone, colorScheme: theme,
    });
    // The server keeps a theme pref; force the shot's theme on the root as well.
    await ctx.addInitScript((t) => {
      try { localStorage.setItem('pref:theme', t); } catch {}
      if (!document.documentElement) return;
      new MutationObserver(() => { if (document.documentElement.dataset.theme !== t) document.documentElement.dataset.theme = t; })
        .observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
      document.documentElement.dataset.theme = t;
    }, theme);
    const p = await ctx.newPage();
    // DIST=<web/dist>: serve that build's assets against one demo binary (CSS / JS iteration).
    if (process.env.DIST) {
      await p.route('**/assets/**', (r) => {
        const f = `${process.env.DIST}${new URL(r.request().url()).pathname}`;
        return existsSync(f) ? r.fulfill({ path: f }) : r.continue();
      });
    }
    p.on('pageerror', (e) => console.log(`page error (${name} ${theme}):`, e.message));
    await ready(p, (opt.zero ? zeroBase : base) + path);
    await steps(p);
    await wait(p, 900);
    // No stray keyboard focus ring from the load (the cursor row stays).
    await p.evaluate(() => { const a = document.activeElement; if (a && a !== document.body && !a.closest('#compose, .palette, dialog')) a.blur(); });
    if (!['cursor-hover', 'stack-open'].includes(name)) await p.mouse.move(2, 450);
    await wait(p, 300);
    await p.screenshot({ path: `${out}/${name}-${theme}.png` });
    n++;
    // Compose shots: drafts live on the server, so one shot's text / Cc would show in the next.
    if (name.startsWith('compose')) {
      await p.evaluate(async () => {
        const t = document.querySelector('#compose input[name=thread]')?.value;
        for (const k of [t, 'new']) if (k) await fetch(`/drafts/${encodeURIComponent(k)}`, { method: 'DELETE' });
      }).catch(() => {});
    }
    await ctx.close();
  }
}
await b.close();
console.log(`${n} screenshots in ${out}`);
