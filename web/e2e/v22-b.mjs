// v22 WP-B acceptance (reply under the thread) against a fresh mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run -p email-server --example demo
//   node web/e2e/v22-b.mjs [base] [--only=timing|draft|done|stay|phone] [--shots=dir]
// Real keys throughout. `stay` changes the after-send pref, so it runs after `done`.
import { chromium } from 'playwright';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8097';
const only = process.argv.find((a) => a.startsWith('--only='))?.slice(7);
const shots = process.argv.find((a) => a.startsWith('--shots='))?.slice(8);
const b = await chromium.launch();
const results = {};
const fail = [];
const check = (name, ok, info = '') => { results[name] = ok ? `ok ${info}`.trim() : `FAIL ${info}`; if (!ok) fail.push(name); };
const settle = (p, ms = 350) => p.waitForTimeout(ms);
const shot = (p, n) => (shots ? p.screenshot({ path: `${shots}/b-${n}.png` }) : undefined);

async function fresh(hash, viewport = { width: 1400, height: 900 }, extra = {}) {
  const ctx = await b.newContext({ viewport, deviceScaleFactor: 1, ...extra });
  const p = await ctx.newPage();
  await p.goto(`${base}/${hash}`);
  await p.waitForSelector('#list .thread-row');
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await settle(p, 400);
  return { ctx, p };
}
const openId = (p) => p.evaluate(() => document.querySelector('#pane article[data-thrid]')?.dataset.thrid ?? null);
async function openFirst(p) {
  // The first row can be a stack head (Enter expands it): click the first plain thread row.
  await p.locator('#list .thread-row[data-thrid]:not(.stack-head) .line').first().click();
  await p.waitForSelector('#pane article[data-thrid] #reply-slot', { state: 'attached' });
  await settle(p, 400);
  return openId(p);
}
const inlineForm = (p) => p.waitForSelector('#reply-slot #compose.inline textarea[name=body]');
const bodyFocused = (p) => p.evaluate(() => {
  const a = document.activeElement;
  return a instanceof HTMLTextAreaElement && a.name === 'body' && !!a.closest('#reply-slot');
});
/** Last message on screen above the form: its box overlaps the scroller's visible box. */
const lastVisible = (p) => p.evaluate(() => {
  const sc = document.querySelector('#pane .thread-body');
  const msgs = sc?.querySelectorAll('ol.messages > li.message');
  const last = msgs?.[msgs.length - 1];
  const form = document.querySelector('#reply-slot #compose');
  if (!sc || !last || !form) return { ok: false };
  const s = sc.getBoundingClientRect(); const m = last.getBoundingClientRect(); const f = form.getBoundingClientRect();
  const shown = Math.min(m.bottom, s.bottom) - Math.max(m.top, s.top);
  return { ok: shown >= 40 && m.top < f.top, shown: Math.round(shown) };
});

// r on an open thread: form in the slot, mail above it, body focused; time at 4x CPU.
if (!only || only === 'timing') {
  const { ctx, p } = await fresh('#needs-answer');
  const id = await openFirst(p);
  await p.keyboard.press('r');
  await inlineForm(p);
  await settle(p, 300);
  const vis = await lastVisible(p);
  check('r: form under the thread, last message visible above', !!id && (await openId(p)) === id && vis.ok, JSON.stringify(vis));
  check('r: body textarea focused', await bodyFocused(p));
  check('r: no context card, pane head kept', (await p.locator('#reply-slot [data-reply-ctx]').count()) === 0 && (await p.locator('#pane .thread .toolbar').count()) === 1);
  await shot(p, 'inline');
  await p.keyboard.press('Escape');
  await settle(p, 200);
  check('Esc 1 closes the form only', (await p.locator('#reply-slot #compose').count()) === 0 && (await openId(p)) === id);
  await p.keyboard.press('Escape');
  await settle(p, 300);
  check('Esc 2 closes the reader', (await openId(p)) === null);
  // Timing: keydown → focused body, 4x CPU, median of 5.
  await p.locator('#list .thread-row[data-thrid]:not(.stack-head) .line').first().click();
  await p.waitForSelector('#pane article[data-thrid] #reply-slot', { state: 'attached' });
  await settle(p, 400);
  const cdp = await ctx.newCDPSession(p);
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: 4 });
  const ms = [];
  for (let i = 0; i < 5; i++) {
    await p.evaluate(() => {
      const w = window; w.__t0 = 0; w.__t1 = 0;
      document.addEventListener('keydown', (e) => { if (e.key === 'r') w.__t0 = performance.now(); }, { capture: true, once: true });
      const tick = () => {
        const a = document.activeElement;
        if (a instanceof HTMLTextAreaElement && a.name === 'body' && a.closest('#reply-slot')) w.__t1 = performance.now();
        else requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
    });
    await p.keyboard.press('r');
    await p.waitForFunction(() => window.__t1 > 0, null, { timeout: 5000 });
    ms.push(await p.evaluate(() => Math.round(window.__t1 - window.__t0)));
    await p.keyboard.press('Escape');
    await settle(p, 300);
  }
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: 1 });
  const med = [...ms].sort((x, y) => x - y)[2];
  results['r to focused body at 4x (ms)'] = ms.join(' ');
  check('r at 4x <= 150 ms (median)', med <= 150, `median ${med}`);
  await ctx.close();
}

// r, text, Esc, r: the text is back.
if (!only || only === 'draft') {
  const { ctx, p } = await fresh('#needs-answer');
  await openFirst(p);
  await p.keyboard.press('r');
  await inlineForm(p);
  await settle(p, 200);
  await p.keyboard.type('draft under the thread');
  await settle(p, 700); // drafts save after 400 ms
  await p.keyboard.press('Escape');
  await settle(p, 200);
  await p.keyboard.press('r');
  await inlineForm(p);
  await settle(p, 300);
  const v = await p.inputValue('#reply-slot textarea[name=body]');
  const note = await p.locator('#reply-slot .draft-note').count();
  check('r, text, Esc, r: draft restored', v.includes('draft under the thread') && note === 1, JSON.stringify({ v: v.slice(0, 40), note }));
  // a reloads the slot (reply all), the draft follows.
  await p.locator('#pane .thread-body').focus();
  await p.evaluate(() => { document.querySelector('#reply-slot #compose').dataset.old = '1'; });
  await p.keyboard.press('a');
  await p.waitForSelector('#reply-slot #compose:not([data-old])');
  await settle(p, 300);
  // The thread's draft (saved as Reply) restores its own mode over the reloaded one.
  results['mode after a (draft wins)'] = await p.evaluate(() => document.querySelector('#reply-slot input[name=mode]:checked')?.value);
  check('a reloads the slot, one form', (await p.locator('#compose').count()) === 1);
  // Full editor: same reply in the pane, text kept.
  await p.click('#reply-slot [data-full-editor]');
  await p.waitForSelector('#pane > #compose:not(.inline)');
  await settle(p, 300);
  const full = await p.inputValue('#pane > #compose textarea[name=body]');
  check('Full editor keeps the text', full.includes('draft under the thread'));
  await ctx.close();
}

// r with after=done (default): next thread opens; undo puts the form back (pane, v21).
if (!only || only === 'done') {
  const { ctx, p } = await fresh('#needs-answer');
  const id = await openFirst(p);
  await p.keyboard.press('r');
  await inlineForm(p);
  await settle(p, 300);
  await p.keyboard.type('ok thanks');
  await p.keyboard.press('Control+Enter');
  await settle(p, 1200);
  const now = await openId(p);
  check('after=done: next thread opens', !!now && now !== id, JSON.stringify({ id, now }));
  // fix WP-2 (R1): undo gives the reply back as the full editor with its context card.
  await p.click('[data-outbox-id] button');
  await settle(p, 1500);
  const r1 = await p.evaluate(() => ({
    body: document.querySelector('#pane #compose textarea[name=body]')?.value ?? null,
    card: document.querySelectorAll('#pane #compose [data-reply-ctx]').length,
    inline: document.querySelector('#pane #compose')?.classList.contains('inline') ?? null,
    toast: document.querySelector('[data-outbox-id]')?.textContent ?? '',
  }));
  check('undo after send and Done: full editor with context card and text', !!r1.body?.includes('ok thanks') && r1.card === 1 && r1.inline === false && /Cancelled/.test(r1.toast), JSON.stringify(r1));
  await ctx.close();
}

// fix WP-2: a live reload of the open thread (SSE resync) keeps an open inline reply and its text.
if (!only || only === 'resync') {
  const { ctx, p } = await fresh('#needs-answer');
  const id = await openFirst(p);
  await p.keyboard.press('r');
  await inlineForm(p);
  await settle(p, 300);
  await p.keyboard.type('kept across a reload');
  // Another device changes the open thread: SSE `thread_updated` -> live.ts reloads it.
  await p.evaluate(() => { const a = document.querySelector('#pane article[data-thrid]'); if (a) a.dataset.e2e = 'old'; });
  const other = await ctx.browser().newContext();
  const q = await other.newPage();
  await q.goto(base + '/');
  await q.evaluate(async (i) => { for (const v of ['false', 'true']) await fetch(`/threads/${i}/read`, { method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded' }, body: `value=${v}` }); }, id);
  await other.close();
  await settle(p, 1200);
  const r = await p.evaluate(() => ({
    fresh: document.querySelector('#pane article[data-thrid]')?.dataset.e2e !== 'old',
    body: document.querySelector('#reply-slot #compose textarea[name=body]')?.value ?? null,
    focused: document.activeElement?.getAttribute('name') ?? null,
    where: (() => { const f = document.getElementById('compose'); return f ? `${f.isConnected} ${f.parentElement?.id} ${f.closest('article')?.dataset.thrid}` : 'none'; })(),
    slots: document.querySelectorAll('#reply-slot').length,
  }));
  check('resync reload: thread re-rendered, inline form and text kept', r.fresh && !!r.body?.includes('kept across a reload') && r.focused === 'body', JSON.stringify(r));
  await ctx.close();
}

// after=stay: thread stays, slot empty; undo puts the form with its text back into the slot.
if (!only || only === 'stay') {
  const { ctx, p } = await fresh('#needs-answer');
  await p.evaluate(() => fetch('/settings', { method: 'POST', headers: { 'Content-Type': 'application/json', 'HX-Request': 'true' }, body: JSON.stringify({ after_send: 'stay' }) }));
  await p.evaluate(() => localStorage.setItem('pref:after_send', 'stay'));
  await p.reload();
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await settle(p, 600);
  const id = await openFirst(p);
  await p.keyboard.press('r');
  await inlineForm(p);
  await settle(p, 300);
  await p.keyboard.type('staying here');
  await p.keyboard.press('Control+Enter');
  await settle(p, 1000);
  const slot = await p.evaluate(() => document.querySelector('#reply-slot')?.children.length ?? -1);
  check('after=stay: thread open, slot empty', (await openId(p)) === id && slot === 0, JSON.stringify({ id, open: await openId(p), slot }));
  await shot(p, 'sent-stay');
  await p.click('[data-outbox-id] button');
  await settle(p, 1200);
  const back = await p.evaluate(() => document.querySelector('#reply-slot #compose textarea[name=body]')?.value ?? null);
  check('undo: form with text back in the slot', !!back?.includes('staying here') && (await openId(p)) === id, String(back).slice(0, 40));
  await ctx.close();
}

// Phone 390x844: form fills the width, Send above the tab bar.
if (!only || only === 'phone') {
  const { ctx, p } = await fresh('#needs-answer', { width: 390, height: 844 }, { hasTouch: true, isMobile: true });
  // Like openFirst: the first row can be a stack head (a tap expands it), so tap a plain thread row.
  await p.locator('#list .thread-row[data-thrid]:not(.stack-head) .line').first().click();
  await p.waitForSelector('#pane article[data-thrid] #reply-slot', { state: 'attached' });
  await settle(p, 400);
  await p.keyboard.press('r');
  await inlineForm(p);
  await settle(p, 400);
  const g = await p.evaluate(() => {
    const f = document.querySelector('#reply-slot #compose').getBoundingClientRect();
    const send = document.querySelector('#reply-slot button[type=submit]').getBoundingClientRect();
    const tab = document.querySelector('#tabbar');
    const tb = tab && getComputedStyle(tab).display !== 'none' ? tab.getBoundingClientRect() : null;
    return { w: Math.round(f.width), vw: innerWidth, sendBottom: Math.round(send.bottom), tabTop: tb ? Math.round(tb.top) : innerHeight };
  });
  check('phone: form fills the width', g.w >= g.vw - 40, JSON.stringify(g));
  check('phone: Send above the tab bar', g.sendBottom <= g.tabTop, JSON.stringify(g));
  await shot(p, 'phone');
  await ctx.close();
}

console.log(JSON.stringify(results, null, 1));
await b.close();
if (fail.length) { console.error('failed:', fail.join(', ')); process.exit(1); }
