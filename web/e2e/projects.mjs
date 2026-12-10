// Projects acceptance (WP-W) against a fresh mock demo that has WP-S merged:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/projects.mjs [base] [--shots=dir] [--fixture]
// `--fixture` answers /projects, /projects.json, /view/project and the project routes from
// web/e2e/fixtures/projects-page.html (no WP-S server needed): it checks the browser side only.
// Real keys throughout; creates and deletes its own project, so run it on a fresh demo.
import { chromium } from 'playwright';
import { readFileSync } from 'node:fs';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const shots = process.argv.find((a) => a.startsWith('--shots='))?.slice(8);
const fixture = process.argv.includes('--fixture');
const b = await chromium.launch();
const fail = [];
const check = (name, ok, info = '') => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${name} ${info}`.trim()); if (!ok) fail.push(name); };
const settle = (p, ms = 400) => p.waitForTimeout(ms);
const shot = (p, n) => (shots ? p.screenshot({ path: `${shots}/${n}.png` }) : undefined);
const page = readFileSync(new URL('./fixtures/projects-page.html', import.meta.url), 'utf8');

async function fresh(hash, viewport = { width: 1400, height: 900 }) {
  const ctx = await b.newContext({ viewport, deviceScaleFactor: 1 });
  const p = await ctx.newPage();
  const errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  if (fixture) await mockServer(p);
  await p.goto(`${base}/${hash}`);
  await p.waitForSelector('#list', { state: 'attached' });
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await settle(p);
  return { ctx, p, errors };
}

/** Fixture mode: the server routes of WP-S, answered locally (rows come from the real Needs answer list). */
async function mockServer(p) {
  const state = { projects: ['Acme', 'Beta'], posts: [] };
  await p.route(/\/projects(\.json|\/|\?|$)|\/view\/project|\/threads\/[^/]+\/projects/, async (r) => {
    const u = new URL(r.request().url());
    const m = r.request().method();
    if (m === 'POST') { state.posts.push({ path: u.pathname, body: r.request().postData() ?? '' }); return r.fulfill({ status: 200, contentType: 'application/json', body: '{}' }); }
    if (u.pathname === '/projects.json') return r.fulfill({ contentType: 'application/json', body: JSON.stringify(state.projects.map((name) => ({ name, label: `Projects/${name}`, threads: 3, unread_threads: 1, last_at: 1, contacts: 2, hue: 210, editable: true }))) });
    if (/\/threads\/[^/]+\/projects/.test(u.pathname)) return r.fulfill({ contentType: 'application/json', body: JSON.stringify({ gm_thrid: 1, projects: [], available: state.projects }) });
    if (u.pathname === '/view/project') {
      const rows = await (await fetch(`${base}/containers/needs-answer`, { headers: { 'HX-Request': 'true' } })).text();
      return r.fulfill({ contentType: 'text/html', body: rows.replace(/<span class="meta">/g, '<span class="meta"><span class="chip chip-kind" data-kind="needs-answer">Needs answer</span>') });
    }
    const want = u.searchParams.get('p');
    const body = want ? page.replace('data-project="Acme">', `data-project="${want}">`).replace('data-proj-name>Acme', `data-proj-name>${want}`) : page;
    return r.fulfill({ contentType: 'text/html', body });
  });
  p.state = state;
}

const names = (p) => p.evaluate(async () => (await (await fetch('/projects.json', { headers: { Accept: 'application/json' } })).json()).map((x) => x.name));
const projectsOf = (p, id) => p.evaluate(async (i) => (await (await fetch(`/threads/${i}/projects`, { headers: { Accept: 'application/json' } })).json()).projects, id);
const NAME = `E2E ${Date.now() % 100000}`;
const RENAMED = `${NAME} renamed`;

{ // g j opens the view; project click lists mixed kinds with chips; People tab
  const { ctx, p, errors } = await fresh('#needs-answer');
  await p.keyboard.press('g');
  await p.keyboard.press('j');
  await p.waitForSelector('#list #projects', { timeout: 5000 }).catch(() => {});
  check('g j opens the Projects view', await p.locator('#list #projects').count() === 1);
  check('hash is #projects', (await p.evaluate(() => location.hash)).startsWith('#projects'));
  const list = await p.locator('#projects .proj-list li[data-project]').allTextContents();
  check('project list shown', list.length > 0, list.join(' | ').replace(/\s+/g, ' '));
  const first = p.locator('#projects .proj-list li[data-project] a').first();
  const firstName = await first.textContent();
  await first.click();
  await p.waitForSelector('#projects .proj-mail .thread-row', { timeout: 5000 }).catch(() => {});
  await settle(p);
  const kinds = await p.evaluate(() => [...new Set([...document.querySelectorAll('#projects .proj-mail .chip-kind')].map((c) => c.dataset.kind))]);
  check('rows carry kind chips', kinds.length >= (fixture ? 1 : 2), kinds.join(','));
  check('hash names the project', (await p.evaluate(() => location.hash)).includes('p='), await p.evaluate(() => location.hash));
  check('current project marked', await p.locator('#projects .proj.current').count() === 1, firstName?.trim());
  check('cursor on first row (j/k work)', await p.locator('#list .thread-row.selected').count() === 1);
  if (!fixture) { // activity axis (demo "Acme relaunch": 54 messages over five months)
    const ax = () => p.evaluate(() => {
      const t = document.querySelector('#projects .proj-tl');
      const m = document.querySelector('#projects .proj-mail');
      const axis = t?.querySelector('.tl-axis');
      if (!t || !m || !axis) return null;
      const dots = [...t.querySelectorAll('.tl-dot')].map((d) => { const r = d.getBoundingClientRect(); return { l: r.left, r: r.right, w: r.width, n: +d.dataset.n }; });
      const a = axis.getBoundingClientRect();
      return {
        above: t.getBoundingClientRect().bottom <= m.getBoundingClientRect().top + 1, h: Math.round(t.getBoundingClientRect().height),
        pts: t.dataset.pts.split(' ').length, n: dots.reduce((s, d) => s + d.n, 0), dots: dots.length,
        overlap: dots.some((d, i) => i && d.l < dots[i - 1].r), round: getComputedStyle(t.querySelector('.tl-dot')).borderRadius,
        firstLeft: dots.length ? Math.round(dots[0].l - a.left) : -1, lastRight: dots.length ? Math.round(a.right - dots[dots.length - 1].r) : -1,
        today: t.querySelector('.tl-edge.r')?.textContent, scroll: axis.scrollWidth > axis.clientWidth + 1, depth: t.dataset.depth,
      };
    });
    const tl = await ax();
    check('axis above the mail, compact (<= 90px), styled', !!tl && tl.above && tl.h <= 90 && tl.round === '50%', JSON.stringify(tl));
    check('axis: every message in a circle, no overlap, no scrollbar', !!tl && tl.n === tl.pts && tl.dots > 1 && !tl.overlap && !tl.scroll, JSON.stringify(tl));
    check('axis: first mail at the left end, Today at the right', !!tl && tl.firstLeft <= 16 && tl.lastRight <= 30 && tl.today === 'Today', JSON.stringify(tl));
    const zoomable = p.locator('#projects .tl-dot:not([data-thrid])');
    await zoomable.first().hover();
    const tip = await p.locator('#projects .tl-tip').innerText().catch(() => '');
    check('hover shows counts and dates', /(sent|received)/.test(tip) && /\w{3} \d/.test(tip), tip.replace(/\n/g, ' | '));
    const n0 = +(await zoomable.first().getAttribute('data-n'));
    await zoomable.first().click();
    await settle(p, 200);
    const z = await ax();
    check('click zooms into the circle (breadcrumb, Zoom out)', !!z && z.depth === '1' && z.n === n0 && z.dots > 1 && await p.locator('#projects .tl-out').isVisible(), JSON.stringify(z));
    await p.keyboard.press('Escape');
    await settle(p, 200);
    check('Esc zooms out', (await ax())?.depth === '0');
    check('focus stays on the axis after Esc', await p.evaluate(() => !!document.activeElement?.closest('.proj-tl')));
  }
  await p.locator('#projects [data-proj-tab=people]').click();
  check('People tab lists contacts', await p.locator('#projects .proj-people .proj-person').count() > 0 && await p.locator('#projects .proj-mail').isHidden());
  if (!fixture) check('People tab hides the timeline', await p.locator('#projects .proj-tl').count() === 0 || await p.locator('#projects .proj-tl').isHidden());
  await shot(p, 'projects-people');
  await p.locator('#projects [data-proj-tab=mail]').click();
  check('Mail tab back', await p.locator('#projects .proj-mail').isVisible());
  // [ and ] step through projects
  const before = await p.evaluate(() => document.querySelector('#projects').dataset.project);
  await p.keyboard.press(']');
  await settle(p, 600);
  const after = await p.evaluate(() => document.querySelector('#projects')?.dataset.project);
  check('] opens the next project', !!after && (after !== before || (await p.locator('#projects .proj-list li[data-project]').count()) === 1), `${before} -> ${after}`);
  if (!fixture) { // a single-mail circle opens its thread (zoom in until there is one)
    await p.locator('#projects .proj-list li[data-project] a').first().click();
    await p.waitForSelector('#projects .tl-dot', { timeout: 5000 }).catch(() => {});
    for (let i = 0; i < 4 && !(await p.locator('#projects .tl-dot[data-thrid]').count()); i++) {
      await p.locator('#projects .tl-dot').first().click();
      await settle(p, 200);
    }
    const one = p.locator('#projects .tl-dot[data-thrid]').first();
    const want = await one.getAttribute('data-thrid').catch(() => null);
    await one.click().catch(() => {});
    await p.waitForSelector('#pane article.thread', { timeout: 5000 }).catch(() => {});
    await settle(p);
    const got = await p.evaluate(() => document.querySelector('#pane article.thread')?.dataset.thrid);
    check('single-mail circle opens the thread', !!want && got === want, `${want} -> ${got}`);
    await p.keyboard.press('Escape');
    await settle(p);
  }
  check('Labels sidebar has no Projects/ entries', !/Projects\//.test(await p.locator('#sidebar').innerText()));
  check('no page errors', errors.length === 0, errors.join(';'));
  await ctx.close();
}

if (!fixture) {
  // New project, Shift P on a row, chip in the thread header
  const { ctx, p } = await fresh('#needs-answer');
  await p.keyboard.press('g'); await p.keyboard.press('j');
  await p.waitForSelector('#projects');
  await p.locator('#projects [data-proj-act=new]').click();
  await p.locator('dialog.proj-dialog input').fill(NAME);
  await p.locator('dialog.proj-dialog .btn-primary').click();
  await p.waitForFunction((n) => document.querySelector('#projects')?.dataset.project === n, NAME, { timeout: 5000 }).catch(() => {});
  check('New project creates and opens it', (await p.evaluate(() => document.querySelector('#projects')?.dataset.project)) === NAME);
  check('empty project shows its empty state', await p.locator('#projects .proj-mail .thread-row').count() === 0);
  if (!fixture) check('empty project has no timeline', await p.locator('#projects .proj-tl').count() === 0);
  // Back in Needs answer: Shift P on the cursor row
  await p.keyboard.press('g'); await p.keyboard.press('a');
  await p.waitForSelector('#list .thread-row[data-thrid]');
  await settle(p);
  const id = await p.evaluate(() => document.querySelector('#list .thread-row[data-thrid]:not(.stack-head)')?.dataset.thrid);
  await p.locator(`#list .thread-row[data-thrid="${id}"]`).first().evaluate((el) => el.scrollIntoView());
  await p.evaluate((i) => document.querySelector(`#list .thread-row[data-thrid="${i}"]`).click(), id).catch(() => {});
  await p.keyboard.press('u'); // back to the list if it opened the reader
  await settle(p);
  await p.keyboard.press('Shift+P');
  await p.waitForSelector('.palette input');
  await p.keyboard.type(NAME);
  await settle(p, 200);
  check('picker lists the project', (await p.locator('.palette li').allTextContents()).some((t) => t.includes(NAME)));
  await shot(p, 'projects-picker');
  await p.keyboard.press('Enter');
  await settle(p, 700);
  check('Shift P adds the thread', (await projectsOf(p, id)).includes(NAME), id);
  // chip in the thread header
  await p.goto(`${base}/#needs-answer`);
  await p.waitForSelector('#list .thread-row');
  await p.evaluate((i) => window.htmx?.ajax?.('get', `/threads/${i}`, '#pane'), id).catch(() => {});
  await p.waitForSelector(`#pane article.thread[data-thrid="${id}"]`, { timeout: 5000 }).catch(() => {});
  check('thread header shows the project chip', await p.locator(`.chip-project[data-project="${NAME}"]`).count() > 0);
  await ctx.close();
}

if (!fixture) {
  // Bulk add of 3 rows via the selection bar
  const { ctx, p } = await fresh('#feed');
  const ids = await p.evaluate(() => [...document.querySelectorAll('#list .thread-row[data-thrid]:not(.stack-head)')].slice(0, 3).map((r) => r.dataset.thrid));
  for (let i = 0; i < ids.length; i++) { await p.keyboard.press('x'); await p.keyboard.press('j'); }
  await settle(p, 200);
  await p.locator('#selbar [data-bulk=project]').click();
  await p.waitForSelector('.palette input');
  await p.keyboard.type(NAME);
  await settle(p, 200);
  await p.keyboard.press('Enter');
  await settle(p, 800);
  const got = await Promise.all(ids.map((i) => projectsOf(p, i)));
  check('bulk bar adds 3 rows', ids.length === 3 && got.every((g) => g.includes(NAME)), JSON.stringify(got));
  await ctx.close();
}

if (!fixture) {
  // Compose: project field, request carries it
  const { ctx, p } = await fresh('#needs-answer');
  await p.keyboard.press('c');
  await p.waitForSelector('select#compose-project');
  check('compose has the project select', true);
  await p.selectOption('select#compose-project', NAME);
  await p.fill('input[name=to]', 'someone@example.test');
  await p.fill('input[name=subject]', 'Project mail');
  await p.fill('textarea[name=body]', 'hello');
  let body = '';
  p.on('request', (r) => { if (r.method() === 'POST' && new URL(r.url()).pathname === '/send') body = r.postData() ?? ''; });
  await p.keyboard.press('Control+Enter');
  await settle(p, 800);
  check('POST /send carries project', new URLSearchParams(body).get('project') === NAME, body.slice(0, 120));
  await ctx.close();
}

if (!fixture) {
  // Rename (Shift R), then delete with the confirm dialog
  const { ctx, p } = await fresh('#projects?p=' + encodeURIComponent(NAME));
  await p.waitForSelector('#projects');
  await p.keyboard.press('Shift+R');
  await p.waitForSelector('dialog.proj-dialog input');
  await p.locator('dialog.proj-dialog input').fill(RENAMED);
  await p.keyboard.press('Enter');
  await p.waitForFunction((n) => document.querySelector('#projects')?.dataset.project === n, RENAMED, { timeout: 5000 }).catch(() => {});
  check('Shift R renames', (await names(p)).includes(RENAMED) && !(await names(p)).includes(NAME));
  await p.locator('#projects [data-proj-act=delete]').click();
  await p.waitForSelector('dialog.confirm-all[open]');
  const text = await p.locator('dialog.confirm-all p').first().textContent();
  check('delete asks with the contract text', new RegExp(`^Delete project ${RENAMED}\\? The Gmail label Projects/${RENAMED} is removed from \\d+ conversations?\\. Mail stays\\.$`).test(text ?? ''), text ?? '');
  check('focus on Cancel', await p.evaluate(() => document.activeElement?.textContent === 'Cancel'));
  await shot(p, 'projects-delete');
  await p.locator('dialog.confirm-all .btn-danger').click();
  await settle(p, 800);
  check('delete removes the project', !(await names(p)).includes(RENAMED));
  await ctx.close();
}

if (!fixture) {
  // Scroll: only the mail rows scroll (head, timeline, list head with chips stay); the tail loads
  // from that scroller. A project of every Done thread (250+ in the demo) gives a second page.
  const PAGED = `${NAME} paged`;
  const { ctx, p } = await fresh('#needs-answer');
  const made = await p.evaluate(async (name) => (await fetch('/projects/bulk', { method: 'POST', headers: { 'Content-Type': 'application/x-www-form-urlencoded', Accept: 'application/json', 'HX-Request': 'true' }, body: new URLSearchParams({ project: name, op: 'add', create: '1', view: 'done', bulk: 'all' }) })).status, PAGED);
  await ctx.close();
  const { ctx: c2, p: q } = await fresh('#projects?p=' + encodeURIComponent(PAGED));
  await q.waitForSelector('#projects .proj-mail #threads li.more', { timeout: 8000 }).catch(() => {});
  const geo = () => q.evaluate(() => {
    const top = (s) => Math.round(document.querySelector(s)?.getBoundingClientRect().top ?? -1);
    const ul = document.querySelector('#projects .proj-mail #threads');
    const chips = document.querySelector('#projects .proj-mail .filters');
    const cs = (el) => (el ? getComputedStyle(el).overflowY : '');
    return {
      head: top('#projects .proj-head'), tl: top('#projects .proj-tl'), chips: top('#projects .proj-mail .filters'),
      ulTop: Math.round(ul?.getBoundingClientRect().top ?? -1), chipsBottom: Math.round(chips?.getBoundingClientRect().bottom ?? -1),
      ulScrolls: ul ? ul.scrollHeight > ul.clientHeight + 10 && /auto|scroll/.test(cs(ul)) : false,
      listScrolls: (() => { const l = document.getElementById('list'); return l.scrollHeight > l.clientHeight + 1 && /auto|scroll/.test(cs(l)); })(),
      rows: document.querySelectorAll('#projects #threads .thread-row').length,
    };
  });
  const a = await geo();
  check('scroll: paged project made', made < 300 && a.rows >= 100, `status ${made}, ${a.rows} rows`);
  check('scroll: rows scroll in ul#threads under the chips, #list does not', a.ulScrolls && !a.listScrolls && a.ulTop >= a.chipsBottom - 1, JSON.stringify(a));
  await shot(q, 'scroll-after');
  await q.evaluate(() => { const ul = document.querySelector('#projects #threads'); ul.scrollTop = ul.scrollHeight; });
  await q.waitForFunction((n) => document.querySelectorAll('#projects #threads .thread-row').length > n, a.rows, { timeout: 6000 }).catch(() => {});
  const b2 = await geo();
  check('scroll: head, timeline and chips stay put', b2.head === a.head && b2.tl === a.tl && b2.chips === a.chips, JSON.stringify({ a, b2 }));
  check('scroll: tail page loads from the rows scroller', b2.rows > a.rows, `${a.rows} -> ${b2.rows}`);
  // j moves the cursor and keeps it in view inside the scroller
  await q.evaluate(() => { document.querySelector('#projects #threads').scrollTop = 0; });
  for (let i = 0; i < 30; i++) await q.keyboard.press('j');
  await settle(q, 200);
  const inView = await q.evaluate(() => {
    const ul = document.querySelector('#projects #threads').getBoundingClientRect();
    const r = document.querySelector('#projects .thread-row.selected')?.getBoundingClientRect();
    return !!r && r.top >= ul.top - 1 && r.bottom <= ul.bottom + 1 && document.querySelector('#projects #threads').scrollTop > 0;
  });
  check('scroll: j keeps the cursor in view', inView);
  // other lists keep #list as their scroller
  await q.keyboard.press('g'); await q.keyboard.press('e');
  await q.waitForSelector('#threads[data-container]:not(.proj-mail *)', { timeout: 5000 }).catch(() => {});
  await settle(q, 600);
  const done = await q.evaluate(() => { const l = document.getElementById('list'); return { y: getComputedStyle(l).overflowY, scrolls: l.scrollHeight > l.clientHeight, proj: !!document.querySelector('#projects') }; });
  check('scroll: Done list still scrolls in #list', !done.proj && done.y === 'auto' && done.scrolls, JSON.stringify(done));
  await c2.close();
}

{ // Phone width: project list above, rows below
  const { ctx, p } = await fresh('#projects', { width: 390, height: 800 });
  await p.waitForSelector('#projects', { timeout: 5000 }).catch(() => {});
  const lay = await p.evaluate(() => {
    const s = document.querySelector('#projects .proj-side')?.getBoundingClientRect();
    const m = document.querySelector('#projects .proj-main')?.getBoundingClientRect();
    const t = document.querySelector('#projects .proj-tl')?.getBoundingClientRect();
    return s && m ? { sideBottom: Math.round(s.bottom), mainTop: Math.round(m.top), overflow: document.documentElement.scrollWidth > innerWidth, tl: t ? Math.round(t.height) : 0 } : null;
  });
  if (!fixture) check('phone: timeline shown and compact', !!lay && lay.tl > 0 && lay.tl <= 280, JSON.stringify(lay));
  check('phone: list above rows, no sideways scroll', !!lay && lay.sideBottom <= lay.mainTop + 1 && !lay.overflow, JSON.stringify(lay));
  await shot(p, 'projects-phone');
  await ctx.close();
}

await b.close();
console.log(fail.length ? `\n${fail.length} FAILED: ${fail.join('; ')}` : '\nall passed');
process.exit(fail.length ? 1 : 0);
