// fix WP-6: where the time of a view switch (`g z`, `g c`, ...) goes at 4x CPU. Traces from the key
// press until the target rows are there (+300 ms), sums trace events (Layout, style, script, ...)
// and the top self-time JS functions. `wall` = rows in the DOM; `to painted frame` = until the frame
// that shows them (fix2).
//   node web/e2e/fix-swap-profile.mjs [base] [keys=gz] [runs=3]
import { chromium } from 'playwright';
const base = process.argv[2] ?? 'http://127.0.0.1:8097';
const keys = (process.argv[3] ?? 'gz').split('');
const runs = Number(process.argv[4] ?? 3);
const done = { z: '#list [data-zen-all] .thread-row', c: '#categories li.cat-row', o: '#list .quad .thread-row', h: '#list .today, #list [data-view=today]' }[keys[1]] ?? '#list .thread-row';
const b = await chromium.launch();
const ev = new Map(); const fn = new Map(); let wall = 0; const walls = []; const frames = [];
for (let i = 0; i < runs; i++) {
  const ctx = await b.newContext({ viewport: { width: 1400, height: 900 }, deviceScaleFactor: 1 });
  const p = await ctx.newPage();
  if (process.env.APPJS) await p.route('**/assets/app.js', (r) => r.fulfill({ path: process.env.APPJS, contentType: 'text/javascript' }));
  if (process.env.APPCSS) await p.route('**/assets/app.css', (r) => r.fulfill({ path: process.env.APPCSS, contentType: 'text/css' }));
  const cdp = await ctx.newCDPSession(p);
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: 4 });
  await p.goto(base + '/#needs-answer');
  await p.waitForSelector('#list .thread-row');
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
  await p.waitForTimeout(1500);
  const events = [];
  cdp.on('Tracing.dataCollected', (d) => events.push(...d.value));
  const end = new Promise((r) => cdp.once('Tracing.tracingComplete', r));
  await cdp.send('Tracing.start', { categories: 'devtools.timeline,disabled-by-default-devtools.timeline,disabled-by-default-v8.cpu_profiler', transferMode: 'ReportEvents' });
  const w = await p.evaluate(async ([keys, sel]) => {
    const t0 = performance.now();
    for (const k of keys) { const t = document.activeElement ?? document.body; t.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true })); t.dispatchEvent(new KeyboardEvent('keyup', { key: k, bubbles: true })); }
    while (!document.querySelector(sel)) { await new Promise((r) => requestAnimationFrame(r)); if (performance.now() - t0 > 8000) return [-1, -1]; }
    const dom = performance.now() - t0;
    // fix2: also until the frame with the rows is painted (rAF, then a task after it).
    await new Promise((r) => requestAnimationFrame(() => setTimeout(r, 0)));
    return [dom, performance.now() - t0];
  }, [keys, done]);
  wall += w[0]; walls.push(w[0]); frames.push(w[1]);
  await p.waitForTimeout(300);
  await cdp.send('Tracing.end'); await end;
  for (const e of events) {
    if (e.ph === 'X' && e.dur && ['Layout', 'UpdateLayoutTree', 'Paint', 'PrePaint', 'Layerize', 'ParseHTML', 'FunctionCall', 'EvaluateScript', 'EventDispatch', 'TimerFire', 'FireAnimationFrame', 'XHRReadyStateChange', 'XHRLoad', 'RunMicrotasks', 'MajorGC', 'MinorGC', 'IntersectionObserverController::computeIntersections', 'HitTest'].includes(e.name)) {
      const k = e.name + (e.name === 'EventDispatch' ? `:${e.args?.data?.type}` : '');
      ev.set(k, (ev.get(k) ?? 0) + e.dur / 1000);
    }
    if (e.name === 'ProfileChunk') {
      const nodes = e.args?.data?.cpuProfile?.nodes ?? []; const s = e.args?.data?.cpuProfile?.samples ?? []; const td = e.args?.data?.timeDeltas ?? [];
      for (const n of nodes) fn.set('#' + n.id, n.callFrame);
      s.forEach((id, k) => { const f = fn.get('#' + id); if (!f || !f.functionName || f.functionName.startsWith('(')) return; const key = `${f.functionName} ${String(f.url).replace(/^.*\//, '')}:${f.lineNumber + 1}`; fn.set(key, (typeof fn.get(key) === 'number' ? fn.get(key) : 0) + (td[k] ?? 0) / 1000); });
    }
  }
  await ctx.close();
}
console.log(`${keys.join(' ')} wall ms avg: ${(wall / runs).toFixed(0)}, median: ${[...walls].sort((a, c) => a - c)[Math.floor(runs / 2)].toFixed(0)}, to painted frame median: ${[...frames].sort((a, c) => a - c)[Math.floor(runs / 2)].toFixed(0)}`);
for (const [k, v] of [...ev].sort((a, c) => c[1] - a[1]).slice(0, 14)) console.log(`${(v / runs).toFixed(1).padStart(7)} ms  ${k}`);
console.log('-- top JS self time');
for (const [k, v] of [...fn].filter(([, v]) => typeof v === 'number').sort((a, c) => c[1] - a[1]).slice(0, 14)) console.log(`${(v / runs).toFixed(1).padStart(7)} ms  ${k}`);
await b.close();
