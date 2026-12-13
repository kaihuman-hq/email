// Agent draft owner UI (agent API plan WP-C, e2e 11) against a fresh mock demo (it adopts a draft):
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8099 cargo run -p email-server --example demo
//   node web/e2e/agent-draft.mjs [base]
// Checks: banner, Send disabled until the first-contact recipient is ticked, server refuses an
// unticked send, an edit makes it a normal draft.
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8099';
const b = await chromium.launch();
const fail = [];
const check = (name, ok, info = '') => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${name} ${info}`.trim()); if (!ok) fail.push(name); };

const ctx = await b.newContext({ viewport: { width: 1400, height: 900 } });
const p = await ctx.newPage();
const errors = [];
p.on('pageerror', (e) => errors.push(String(e)));
await p.goto(`${base}/`);
await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
await p.waitForTimeout(400);

const list = await p.evaluate(async () => (await fetch('/drafts', { headers: { accept: 'application/json' } })).json());
const row = list.find((d) => d.origin === 'agent');
check('agent draft listed with origin agent + client', !!row && !!row.client, JSON.stringify(row));
check('not merged into new', !!row && row.key.startsWith('agent:'));
check('sidebar entry', (await p.locator('#sidebar [data-parked=agent]').count()) === 1);

await p.evaluate((k) => window.htmx.ajax('get', `/compose?draft=${encodeURIComponent(k)}`, '#pane'), row.key);
await p.waitForSelector('#pane .agent-banner', { timeout: 5000 });
const banner = await p.textContent('#pane .agent-banner');
check('banner text', /Written by/.test(banner) && /send requested/.test(banner), banner.replace(/\s+/g, ' '));
check('To filled', (await p.inputValue('#pane input[name=to]')).includes('nora@partner-first.example'));
const ticks = p.locator('#pane input[data-agent-tick]');
check('first-contact tick present', (await ticks.count()) >= 1);
const send = p.locator('#pane .sheet-foot button[type=submit]');
await p.waitForTimeout(1500); // the chunk mounts after the first rows
check('Send disabled until ticked', await send.isDisabled());
// Server side: a post without the tick is refused whatever the browser does.
const refused = await p.evaluate(async (k) => {
  const r = await fetch('/send', {
    method: 'POST',
    headers: { 'content-type': 'application/x-www-form-urlencoded' },
    body: new URLSearchParams({ from: 'me@example.com', to: 'nora@partner-first.example', subject: 'x', body: 'y', agent_draft: k }),
  });
  return r.status;
}, row.key);
check('server refuses unticked send', refused >= 400 && refused < 500, String(refused));
for (let i = 0; i < (await ticks.count()); i++) await ticks.nth(i).check();
check('Send enabled after ticking', await send.isEnabled());
// An edit makes it a normal draft.
await p.fill('#pane textarea[name=body]', 'Edited by the owner');
const adopted = await p
  .waitForFunction(async (k) => {
    const r = await (await fetch('/drafts', { headers: { accept: 'application/json' } })).json();
    return r.find((d) => d.key === k)?.origin === 'local';
  }, row.key, { timeout: 8000 })
  .then(() => true, () => false);
check('edit adopts the draft (origin local)', adopted);
check('no page errors', errors.length === 0, errors.join('; '));
await b.close();
if (fail.length) { console.log(`\n${fail.length} failed`); process.exit(1); }
