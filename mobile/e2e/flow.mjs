// End-to-end flow of the web export, in either back end:
//   server (default): the real /api/v1 of a FRESH mock demo (it changes the demo's data; restart the
//                     demo before each run)
//   --demo:           the fixture back end ("Try the demo", ?demo=1; a page load resets it)
// Steps: core (Pair / demo -> Today, direct loads close to Today, swipe Done + Undo, thread, Later,
// reply, Send + Undo), M4 More screens, M3 thread actions / sheets / select, then the destructive end
// (Screener deck, Clear, Zero) and leaving the demo. Data per back end: data.mjs. Exit 1 on a miss.
//
//   (cd mobile && pnpm install && npx expo export --platform web)
//   DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist DEMO_SEND_FAILED=1 DEMO_SYNC_PROBLEM=1 <demo binary built
//     with cargo build --release -p email-server --example demo>
//   node mobile/e2e/flow.mjs http://127.0.0.1:8099/m/ [--demo]
import { launch } from './lib.mjs';
import { DATA } from './data.mjs';
import { core, coreEnd, leaveDemo, start } from './steps-core.mjs';
import { m3 } from './steps-m3.mjs';
import { m4 } from './steps-m4.mjs';
import { todo } from './steps-todo.mjs';
import { zero } from './steps-zero.mjs';

const demo = process.argv.includes('--demo');
const only = process.argv.find((a) => a.startsWith('--only='))?.slice(7).split(','); // debugging aid
let failed = 0;
const check = (name, ok) => { console.log(ok ? 'ok  ' : 'FAIL', name); if (!ok) failed++; };
const skip = (name, why) => console.log(`skip ${name} (${why})`);
const wait = (state) => async (loc, ms = 6000) => loc.first().waitFor({ state, timeout: ms }).then(() => true, () => false);
const ctx = { check, skip, seen: wait('visible'), gone: wait('detached'), hidden: wait('hidden'), D: demo ? DATA.demo : DATA.server, demo };
console.log(`back end: ${demo ? 'fixture (--demo)' : 'server /api/v1'}`);

const { browser, page } = await launch('light');
ctx.page = page;
if (only && !only.includes('core')) await start(page, demo);
for (const [name, fn] of [['core', core], ['m4', m4], ['todo', todo], ['m3', m3], ['zero', zero], ['end', coreEnd]]) {
  if (only && !only.includes(name)) continue;
  try {
    await fn(ctx);
  } catch (e) {
    console.log(`FAIL exception (${name}):`, e.message.split('\n').slice(0, 3).join(' | '));
    failed++;
    await page.screenshot({ path: `/tmp/flow-fail-${name}.png` }).catch(() => {});
  }
}
await browser.close();

if (!only || only.includes('leave')) {
  try {
    await leaveDemo(ctx);
  } catch (e) {
    console.log('FAIL exception (leave demo):', e.message.split('\n')[0]);
    failed++;
  }
}
console.log(failed ? `${failed} miss(es)` : 'flow passed');
process.exit(failed ? 1 : 0);
