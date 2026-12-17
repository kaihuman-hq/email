// Sweep acceptance (zero plan WP-D) against a FRESH mock demo (it moves and deletes mail):
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/sweep.mjs [base] [--shots=docs/design/zero]
// Checks: batches render, `z` undoes a batch, "+ rule" saves a smart rule, Enter per batch reaches
// the end card, a Done that crosses a learning bar shows the suggestion line, the Screener
// preselects Records / Feed for machine senders. --shots: light + dark screens.
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const shots = process.argv.find((a) => a.startsWith('--shots='))?.slice(8);
const b = await chromium.launch();
const fail = [];
const check = (name, ok, info = '') => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${name} ${info}`.trim()); if (!ok) fail.push(name); };
const settle = (p, ms = 400) => p.waitForTimeout(ms);

async function fresh(hash, scheme = 'light', viewport = { width: 1440, height: 960 }) {
  const ctx = await b.newContext({ viewport, deviceScaleFactor: shots ? 2 : 1, colorScheme: scheme });
  const p = await ctx.newPage();
  const errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  await p.goto(`${base}/${hash}`);
  await p.waitForSelector('#list', { state: 'attached' });
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await settle(p, 600);
  return { ctx, p, errors };
}
const shot = async (p, name, scheme) => { if (shots) await p.screenshot({ path: `${shots}/desktop-${name}-${scheme}.png` }); };
const batches = (p) => p.$$eval('#sweep-batches > li.sweep-batch:not(.leaving)', (ls) => ls.map((l) => ({ id: l.dataset.batch, title: l.dataset.title, cursor: l.classList.contains('cursor') })));
const openSweep = async (p) => {
  await p.keyboard.press('g'); await p.keyboard.press('q');
  await p.waitForSelector('#list #sweep', { timeout: 6000 });
  // late.ts (sweep.ts) mounts after the first rows; wait until the cursor is painted.
  await p.waitForSelector('#sweep-batches > li.cursor, #sweep .sweep-end', { timeout: 8000 });
  await settle(p);
};
const actResponse = (p) => p.waitForResponse((r) => r.url().endsWith('/sweep/act'), { timeout: 6000 });

// Screens first, while the demo is fresh.
if (shots) {
  for (const scheme of ['light', 'dark']) {
    const { ctx, p } = await fresh('#sweep', scheme);
    await p.waitForSelector('#sweep-batches > li.cursor, #sweep .sweep-end', { timeout: 8000 }).catch(() => {});
    await settle(p, 500);
    await shot(p, 'sweep', scheme);
    await p.keyboard.press(' '); await settle(p, 250);
    await shot(p, 'batch-open', scheme);
    if (await p.$('#sweep .sweep-setup')) { await p.$eval('#sweep .sweep-setup', (x) => x.scrollIntoView()); await shot(p, 'setup', scheme); }
    await ctx.close();
    const o = await fresh('#overview', scheme);
    await o.p.waitForSelector('.sweep-link', { timeout: 8000 }).catch(() => {});
    await settle(o.p, 500);
    await shot(o.p, 'overview', scheme);
    await o.ctx.close();
  }
}


{ // Suggestion line after the Delete that crosses a bar (demo: 3 unopened MediaMarkt notices, 9908-9910).
  const { ctx, p, errors } = await fresh('#needs-answer');
  await p.waitForSelector('#threads .thread-row[data-thrid="9908"]', { timeout: 8000 }).catch(() => {});
  const seen = p.waitForSelector('#suggest-root .suggest-toast', { timeout: 15000 }).then(() => true, () => false);
  for (const id of ['9908', '9909', '9910']) {
    await p.click(`#threads .thread-row[data-thrid="${id}"] .subject`).catch(() => {});
    await p.waitForSelector('#pane article.thread', { timeout: 5000 }).catch(() => {});
    await settle(p, 300);
    await p.keyboard.press('#');
    await settle(p, 700);
    if (await p.$('#app.has-pane')) { await p.keyboard.press('Escape'); await settle(p, 300); }
  }
  check('Delete shows a rule suggestion line', await seen);
  check('suggestion offers Yes and Not now', /Yes.*Not now/.test(await p.textContent('#suggest-root .suggest-toast').catch(() => '') ?? ''));
  await shot(p, 'toast', 'light');
  check('no page errors (suggest)', errors.length === 0, errors.join(' | '));
  await ctx.close();
}

{ // Batches, undo, + rule, Enter to the end
  const { ctx, p, errors } = await fresh('#needs-answer');
  await openSweep(p);
  const first = await batches(p);
  check('g q opens Sweep with batches', first.length >= 3, `${first.length}: ${first.map((x) => x.title).join(', ')}`);
  check('first batch has the cursor', first[0]?.cursor === true);
  check('head line counts batches', /\d+ batch(es)? · \d+ mails? · /.test(await p.textContent('#sweep .sweep-sum') ?? ''));

  // `j` moves, `k` back.
  await p.keyboard.press('j'); await settle(p, 150);
  check('j moves the cursor', (await batches(p))[1]?.cursor === true);
  await p.keyboard.press('k'); await settle(p, 150);

  // Space opens the batch rows.
  await p.keyboard.press(' '); await settle(p, 150);
  check('Space opens the batch', await p.$eval('#sweep-batches > li.cursor', (l) => l.classList.contains('open')));
  await p.keyboard.press(' ');

  // Skip, then z brings it back (after the reload).
  const skipped = first[0].id;
  let r = actResponse(p);
  await p.keyboard.press('s');
  await r;
  await settle(p);
  check('s skips the batch', !(await batches(p)).some((x) => x.id === skipped));
  const reload = p.waitForResponse((x) => x.url().endsWith('/sweep') && x.request().method() === 'GET', { timeout: 6000 }).catch(() => null);
  await p.keyboard.press('z');
  await reload;
  await p.waitForSelector('#sweep-batches > li.cursor', { timeout: 6000 }).catch(() => {});
  await settle(p);
  check('z undoes the skip', (await batches(p)).some((x) => x.id === skipped));

  // A batch with "+ rule": act with the rule on, a rule id comes back.
  const withRule = await p.$('#sweep-batches > li.sweep-batch:has(input.sb-rule-on:checked)');
  if (withRule) {
    if (shots) { await withRule.click({ position: { x: 8, y: 8 } }); await settle(p, 200); }
    r = actResponse(p);
    await withRule.$eval('[data-sweep-act=suggest]', (x) => x.click());
    const j = await (await r).json();
    check('+ rule saves a smart rule', typeof j.rule_id === 'number', JSON.stringify(j).slice(0, 120));
  } else check('+ rule saves a smart rule', false, 'no batch offers a rule');

  // Enter on every batch reaches the end card.
  let n = 0;
  let acts = 0;
  const left = (await batches(p)).length;
  while ((await batches(p)).length && n < 60) {
    r = actResponse(p);
    await p.keyboard.press('Enter');
    await r.then(() => acts++, () => {});
    await settle(p, 300);
    n++;
  }
  check('Enter per batch ends at the end card', !!(await p.waitForSelector('#sweep .sweep-end', { timeout: 3000 }).catch(() => null)), `${n} presses, ${acts} acts, ${left} batches`);
  await settle(p, 600);
  await shot(p, 'zero-end', 'light');
  check('no page errors (sweep)', errors.length === 0, errors.join(' | '));
  await ctx.close();
}

{ // Screener: machine senders preselect their destination (F5)
  const { ctx, p } = await fresh('#screener');
  await p.waitForSelector('#threads.screener', { timeout: 6000 }).catch(() => {});
  const picks = await p.$$eval('#threads.screener li.screener-row', (ls) => ls.map((l) => ({
    hint: l.querySelector('[data-suggest-dest]')?.getAttribute('data-suggest-dest') ?? '',
    sel: l.querySelector('form.decide select[name=target]')?.value ?? '',
  })));
  const hinted = picks.filter((x) => x.hint);
  check('Screener preselects the suggested destination', hinted.length > 0 && hinted.every((x) => x.sel === x.hint), JSON.stringify(picks));
  await ctx.close();
}

if (shots) { // dark end card + toast-free list
  const { ctx, p } = await fresh('#sweep', 'dark');
  await p.waitForSelector('#sweep .sweep-end', { timeout: 8000 }).catch(() => {});
  await settle(p, 500);
  await shot(p, 'zero-end', 'dark');
  await ctx.close();
}

await b.close();
console.log(fail.length ? `\n${fail.length} failed: ${fail.join(', ')}` : '\nall passed');
process.exit(fail.length ? 1 : 0);
