// "Describe a rule" (on-device AI) against a fresh mock demo, LanguageModel stubbed:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/ai-rule.mjs [base] [--shots=docs/design/rules]
// Flow: propose -> card sentence -> Refine (prev draft goes along) -> Use rule fills the editor; nothing is saved.
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const shots = process.argv.find((a) => a.startsWith('--shots='))?.slice(8);
const b = await chromium.launch();
const fail = [];
const check = (name, ok, info = '') => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${name} ${info}`.trim()); if (!ok) fail.push(name); };

const first = { name: 'News', match: 'all', conditions: [{ field: 'from', op: 'ends_with', value: '@news.com' }], actions: [{ type: 'add_label', label: 'Newsletters' }, { type: 'archive' }] };
const second = { ...first, conditions: [...first.conditions, { field: 'subject', op: 'starts_with', value: 'Weekly' }], actions: [...first.actions, { type: 'mark_read' }] };

const ctx = await b.newContext({ viewport: { width: 1400, height: 900 }, deviceScaleFactor: shots ? 2 : 1 });
const p = await ctx.newPage();
const errors = [];
p.on('pageerror', (e) => errors.push(String(e)));
await p.addInitScript(([a, c]) => {
  window.__prompts = [];
  window.LanguageModel = {
    availability: async () => 'available',
    create: async () => ({ prompt: async (t) => { window.__prompts.push(t); return JSON.stringify(/mark it read/i.test(t) ? c : a); } }),
  };
}, [first, second]);
let saved = 0;
p.on('request', (r) => { if (r.method() === 'POST' && /\/smart-rules(\?|$)/.test(r.url())) saved++; });
await p.goto(`${base}/#feed`);
await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
await p.evaluate(() => window.htmx.ajax('get', '/smart-rules', '#pane'));
await p.waitForSelector('#pane .rule-ai form.rule-words', { timeout: 8000 });
check('describe box on the rules page', true);
check('editor still closed', await p.$eval('#pane .rule-editor', (e) => e.hidden));

await p.fill('#pane .rule-ai input[name=words]', 'archive newsletters from @news.com and label them Newsletters');
await p.click('#pane .rule-ai button[type=submit]');
await p.waitForSelector('#pane .rule-ai-card:not([hidden]) .rule-ai-sum');
const s1 = await p.textContent('#pane .rule-ai-sum');
check('card sentence', /From domain is “news\.com”/.test(s1) && /Newsletters/.test(s1) && /Done/.test(s1), s1);
check('card has Use / Refine / Discard', (await p.$$('#pane .rule-ai-actions button')).length === 3);
if (shots) await p.screenshot({ path: `${shots}/ai-rule-proposal.png` });

await p.click('[data-ai-refine]');
await p.fill('#pane .rule-ai-refine input', 'also mark it read, subject starts with Weekly');
await p.click('#pane .rule-ai-refine button[type=submit]');
await p.waitForFunction(() => /Subject starts with/.test(document.querySelector('#pane .rule-ai-sum')?.textContent ?? ''));
const s2 = await p.textContent('#pane .rule-ai-sum');
check('refined sentence', /mark it read/.test(s2) && /Subject starts with “Weekly”/.test(s2), s2);
const prompts = await p.evaluate(() => window.__prompts);
check('refine sent the previous draft', prompts.length === 2 && /"news\.com"/.test(prompts[1]) && /Weekly/.test(prompts[1]), String(prompts.length));

await p.click('[data-ai-use]');
await p.waitForSelector('#pane .rule-editor:not([hidden]) .cond-row');
const rows = await p.$$eval('#pane .cond-row', (rs) => rs.map((r) => [...r.querySelectorAll('select')].map((s) => s.value).join('/') + ':' + (r.querySelector('[name=value]')?.value ?? '')));
check('editor: from domain + starts_with', rows.length === 2 && /^from_domain\/equals:news\.com$/.test(rows[0]) && /^subject\/starts_with:Weekly$/.test(rows[1]), rows.join(' | '));
check('editor: actions filled', (await p.$$('#pane .act-row')).length === 3);
check('nothing saved', saved === 0);
if (shots) await p.screenshot({ path: `${shots}/ai-rule-editor.png` });

// Discard path
await p.evaluate(() => window.htmx.ajax('get', '/smart-rules', '#pane'));
await p.waitForSelector('#pane .rule-ai form.rule-words');
await p.fill('#pane .rule-ai input[name=words]', 'archive news');
await p.click('#pane .rule-ai button[type=submit]');
await p.waitForSelector('#pane .rule-ai-card:not([hidden])');
await p.click('[data-ai-discard]');
check('discard hides card', await p.$eval('#pane .rule-ai-card', (e) => e.hidden));
check('no page errors', errors.length === 0, errors.join(' | '));
await b.close();
if (fail.length) { console.log(`FAILED: ${fail.join(', ')}`); process.exit(1); }
