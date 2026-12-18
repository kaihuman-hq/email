// List flicker check (fresh mock demo): deletes three rows with the row button at one spot, waits for the
// list refresh 4 s later and logs every frame where the view pills, cursor, hover or list top change.
// Fails when the view pills vanish or the list moves (the flicker fixed in motion.ts::keepClientParts).
//   node web/e2e/list-flicker.mjs [base] [view]     DIST=web/dist serves another web build
import { createRequire } from 'module'; const { chromium } = createRequire(import.meta.url)('playwright');
const base = process.argv[2] ?? 'http://127.0.0.1:8099';
const view = process.argv[3] ?? 'feed';
const b = await chromium.launch();
const p = await b.newPage({ viewport: { width: 1440, height: 900 } });
import fs2 from 'fs';
if (process.env.DIST) await p.route('**/assets/**', (r) => { const u = new URL(r.request().url()); const f = process.env.DIST + u.pathname; if (!fs2.existsSync(f)) return r.continue(); r.fulfill({ body: fs2.readFileSync(f), contentType: f.endsWith('.js') ? 'text/javascript' : f.endsWith('.css') ? 'text/css' : undefined }); });
await p.goto(base + '/#' + view);
await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
await p.waitForSelector('#threads .thread-row');
await p.waitForTimeout(2500);
await p.evaluate(() => {
  const log = (window.__log = []); let last = '';
  const t0 = performance.now();
  const tick = () => {
    const vp = !!document.querySelector('#list > nav.view-pills');
    const sel = document.querySelectorAll('#threads .thread-row.selected').length;
    const hov = document.querySelectorAll('#threads .thread-row.hover, #threads .thread-row:hover').length;
    const ra = document.querySelectorAll('#threads .thread-row:is(.hover,:hover) > .row-actions').length;
    const th = document.querySelector('#threads');
    const top = th ? Math.round(th.getBoundingClientRect().top) : -1;
    const n = document.querySelectorAll('#threads > li').length;
    const sb=document.querySelector('#sidebar'); const sbh = sb ? sb.querySelectorAll('*').length : 0; const bar=document.querySelectorAll('#app > *').length; const s = `sb=${sbh} app=${bar} vp=${vp} sel=${sel} hov=${hov} ra=${ra} top=${top} li=${n}`;
    if (s !== last) { log.push(Math.round(performance.now() - t0) + ' ' + s); last = s; }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
});
const row = p.locator('#threads > li:not(.stack) > .thread-row').nth(2);
const box = await row.boundingBox();
await p.mouse.move(box.x + box.width - 150, box.y + box.height / 2);
await p.waitForTimeout(300);
for (let k = 0; k < 3; k++) {
  await p.evaluate(() => window.__log.push(Math.round(performance.now()) + ' CLICK'));
  await p.locator('.thread-row:is(.hover,:hover) [data-act=trash]').first().click({ timeout: 2000 }).catch((e) => console.log('noclick'));
  await p.waitForTimeout(700);
}
await p.waitForTimeout(6000);
const log = await p.evaluate(() => window.__log);
console.log(log.join('\n'));
await b.close();
const tops = new Set(log.filter((l) => l.includes('top=')).map((l) => l.match(/top=(-?\d+)/)[1]));
const bad = log.some((l) => l.includes('vp=false')) || tops.size > 1;
console.log(bad ? 'FAIL: the list jumped during a refresh' : 'ok: no jump');
process.exit(bad ? 1 : 0);
