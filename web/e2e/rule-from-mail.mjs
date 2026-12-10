// "Create rule from this email" acceptance against a fresh mock demo (it creates a rule and moves mail):
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/rule-from-mail.mjs [base] [--shots=docs/design/rules]
// Entries: Shift L on a list row, palette on an open thread, Shift L on a stack head, row More.
// Flow: sender address -> new label + Done, also applied to existing mail.
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const shots = process.argv.find((a) => a.startsWith('--shots='))?.slice(8);
const b = await chromium.launch();
const fail = [];
const check = (name, ok, info = '') => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${name} ${info}`.trim()); if (!ok) fail.push(name); };
const settle = (p, ms = 400) => p.waitForTimeout(ms);
const shot = (p, n) => (shots ? p.screenshot({ path: `${shots}/${n}.png` }) : undefined);

async function fresh(hash, viewport = { width: 1400, height: 900 }, scheme = 'light') {
  const ctx = await b.newContext({ viewport, deviceScaleFactor: shots ? 2 : 1, colorScheme: scheme });
  const p = await ctx.newPage();
  const errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  await p.goto(`${base}/${hash}`);
  await p.waitForSelector('#list', { state: 'attached' });
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await p.waitForSelector('#threads .thread-row', { timeout: 8000 }).catch(() => {});
  await settle(p);
  return { ctx, p, errors };
}
const editor = (p) => p.waitForSelector('#pane .rule-from-mail', { timeout: 5000 }).then(() => true, () => false);
const picks = (p) => p.$$eval('#pane .rule-pick', (ls) => ls.map((l) => ({ id: l.querySelector('input').value, on: l.querySelector('input').checked, text: l.textContent.trim() })));
const searchRows = (p, q) => p.evaluate(async (s) => {
  const h = await (await fetch(`/search?q=${encodeURIComponent(s)}`, { headers: { 'HX-Request': 'true' } })).text();
  return [...new DOMParser().parseFromString(h, 'text/html').querySelectorAll('.thread-row[data-thrid]')].map((r) => r.dataset.thrid);
}, q);
const LABEL = `Receipts ${Date.now() % 10000}`;

{ // Shift L on a plain row: picker, prefilled actions, live count, create + apply
  const { ctx, p, errors } = await fresh('#feed');
  const row = p.locator('#threads li:not(.stack) > .thread-row[data-thrid]').first();
  await row.click({ position: { x: 4, y: 4 }, modifiers: [] }).catch(() => {});
  await p.keyboard.press('Escape');
  const target = await p.evaluate(() => {
    const r = document.querySelector('#threads .thread-row.selected[data-thrid]') ?? document.querySelector('#threads li:not(.stack) > .thread-row[data-thrid]');
    r?.classList.add('selected');
    return { id: r?.dataset.thrid ?? '', from: r?.dataset.from ?? '' };
  });
  await p.keyboard.press('Shift+L');
  check('Shift L opens the editor from the email', await editor(p));
  const ps = await picks(p);
  check('candidates: sender address checked by default', ps.some((x) => x.id === 'from' && x.on), ps.map((x) => `${x.on ? '[x]' : '[ ]'} ${x.text}`).join(' | '));
  check('candidates offer domain and subject', ps.some((x) => x.id === 'domain') && ps.some((x) => x.id.startsWith('subject')));
  const fromVal = await p.inputValue('#pane .cond-row [name=value]');
  check('condition row = sender address', fromVal.length > 0 && (!target.from || fromVal.toLowerCase() === target.from.toLowerCase()), fromVal);
  const acts = await p.$$eval('#pane .act-row [name=type]', (s) => s.map((x) => x.value));
  check('actions prefilled: add label + Done', acts.join(',') === 'add_label,archive', acts.join(','));
  check('label input has focus', await p.evaluate(() => document.activeElement?.getAttribute('name') === 'label'));
  await p.keyboard.type(LABEL);
  await p.waitForFunction(() => /\d/.test(document.querySelector('#pane .rule-count')?.textContent ?? ''), null, { timeout: 5000 }).catch(() => {});
  const name = await p.inputValue('#pane [name=name]');
  check('name follows the choice', name.includes(LABEL) && name.includes('Done'), name);
  const count = await p.textContent('#pane .rule-count');
  check('dry run counts matches', /[1-9]/.test(count ?? ''), count ?? '');
  check('apply-to-existing offered and on', await p.isChecked('#pane [name=apply-now]'), await p.textContent('#pane .rule-apply-now'));
  // Subject is / contains are exclusive.
  await p.check('#pane .rule-pick input[value=subject-is]').catch(() => {});
  await p.check('#pane .rule-pick input[value=subject-has]').catch(() => {});
  const subj = (await picks(p)).filter((x) => x.id.startsWith('subject') && x.on).map((x) => x.id);
  check('subject is / contains: one at a time', subj.join() === 'subject-has', subj.join());
  check('two condition rows now', (await p.locator('#pane .cond-row').count()) === 2);
  await shot(p, 'rule-from-mail-picker');
  await p.uncheck('#pane .rule-pick input[value=subject-has]');
  check('back to one condition', (await p.locator('#pane .cond-row').count()) === 1);
  await p.click('#pane .rule-foot .btn-primary');
  await p.waitForSelector('#pane #smart-rules .rule-list', { timeout: 5000 }).catch(() => {});
  await p.waitForFunction(() => /Rule created/.test(document.body.textContent ?? ''), null, { timeout: 5000 }).catch(() => {});
  check('toast reports the applied rule', /Rule created · \d+ conversation/.test(await p.evaluate(() => document.body.textContent ?? '')));
  const rules = await p.evaluate(async () => (await (await fetch('/smart-rules', { headers: { Accept: 'application/json' } })).json()));
  const r = rules.find((x) => x.actions.some((a) => a.label === LABEL));
  check('rule saved: from equals + add label + archive', !!r && r.conditions.conditions[0]?.field === 'from' && r.actions.map((a) => a.type).join() === 'add_label,archive', JSON.stringify(r ?? {}));
  const labelled = await searchRows(p, `label:"${LABEL}"`);
  check('existing mail got the new label', labelled.includes(target.id), labelled.join(','));
  const inDone = await searchRows(p, `label:"${LABEL}" in:done`);
  check('and is Done', inDone.length === labelled.length && inDone.length > 0, `${inDone.length}/${labelled.length}`);
  await p.keyboard.press('Escape');
  await settle(p, 800);
  check('the row left Feed', (await p.locator(`#threads .thread-row[data-thrid="${target.id}"]`).count()) === 0);
  await shot(p, 'rule-from-mail-saved');
  check('no page errors (row)', errors.length === 0, errors.join(' | '));
  await ctx.close();
}

{ // Palette on an open thread
  const { ctx, p, errors } = await fresh('#needs-answer');
  await p.keyboard.press('j');
  await p.keyboard.press('Enter');
  await p.waitForSelector('#pane article[data-thrid]', { timeout: 5000 }).catch(() => {});
  await p.keyboard.press('Control+k');
  await p.waitForSelector('#palette input, [role=dialog] input', { timeout: 5000 }).catch(() => {});
  await p.keyboard.type('create rule');
  await settle(p, 200);
  const hint = await p.evaluate(() => [...document.querySelectorAll('[role=option], li')].find((x) => /Create rule from this email/.test(x.textContent ?? ''))?.textContent ?? '');
  check('palette lists the command with its key', /Create rule from this email/.test(hint) && /L/.test(hint), hint.replace(/\s+/g, ' '));
  await p.keyboard.press('Enter');
  check('palette on an open thread opens the editor', await editor(p));
  await shot(p, 'rule-from-mail-thread');
  check('no page errors (thread)', errors.length === 0, errors.join(' | '));
  await ctx.close();
}

{ // Stack head: candidates include the stack
  const { ctx, p, errors } = await fresh('#feed');
  const has = await p.evaluate(() => {
    const h = document.querySelector('#threads li.stack > .stack-head');
    if (!h) return false;
    document.querySelectorAll('#threads .selected').forEach((x) => x.classList.remove('selected'));
    h.classList.add('selected');
    return true;
  });
  if (has) {
    await p.keyboard.press('Shift+L');
    check('Shift L on a stack head opens the editor', await editor(p));
    const ps = await picks(p);
    check('stack head offers "In stack"', ps.some((x) => x.id === 'stack'), ps.map((x) => x.text).join(' | '));
  } else console.log('skip stack head (none in Feed)');
  check('no page errors (stack)', errors.length === 0, errors.join(' | '));
  await ctx.close();
}

{ // Row More -> palette entry; phone and dark screenshots
  const { ctx, p, errors } = await fresh('#needs-answer');
  const row = p.locator('#threads li:not(.stack) > .thread-row[data-thrid]').nth(1);
  await row.hover();
  await settle(p, 200);
  const more = row.locator('[data-act=more]');
  if (await more.count()) {
    await more.click();
    await p.keyboard.type('create rule');
    await settle(p, 200);
    await p.keyboard.press('Enter');
    check('row More -> palette opens the editor', await editor(p));
  } else check('row More button present', false);
  check('no page errors (more)', errors.length === 0, errors.join(' | '));
  await ctx.close();
  if (shots) {
    const d = await fresh('#needs-answer', { width: 1400, height: 900 }, 'dark');
    await d.p.keyboard.press('j');
    await d.p.keyboard.press('Shift+L');
    await editor(d.p);
    await d.p.keyboard.type('Orders');
    await settle(d.p, 600);
    await shot(d.p, 'rule-from-mail-dark');
    await d.ctx.close();
    const m = await fresh('#needs-answer', { width: 390, height: 844 });
    await m.p.evaluate(() => document.querySelector('#threads li:not(.stack) > .thread-row[data-thrid]')?.classList.add('selected'));
    await m.p.keyboard.press('Shift+L');
    await editor(m.p);
    await settle(m.p, 600);
    await shot(m.p, 'rule-from-mail-phone');
    await m.ctx.close();
  }
}

await b.close();
console.log(fail.length ? `\n${fail.length} FAILED: ${fail.join('; ')}` : '\nall passed');
process.exit(fail.length ? 1 : 0);
