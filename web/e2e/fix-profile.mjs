// fix WP-5: CPU profile of the first load at 4x throttle (CDP Profiler). Prints the top self-time functions.
//   node web/e2e/fix-profile.mjs [base] [runs]
import { chromium } from 'playwright';
const base = process.argv[2] ?? 'http://127.0.0.1:8097';
const runs = Number(process.argv[3] ?? 3);
// Optional unminified app.js (`vite build --minify false --outDir <dir>`) for readable function names.
const unmin = process.argv[4];
const b = await chromium.launch();
const self = new Map();
let total = 0;
for (let i = 0; i < runs; i++) {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 800 } });
  const p = await ctx.newPage();
  const cdp = await ctx.newCDPSession(p);
  if (unmin) await p.route('**/assets/app.js', (r) => r.fulfill({ path: unmin + '/assets/app.js', contentType: 'text/javascript' }));
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: 4 });
  await cdp.send('Profiler.enable');
  await cdp.send('Profiler.setSamplingInterval', { interval: 200 });
  await cdp.send('Profiler.start');
  await p.goto(base + '/');
  await p.waitForSelector('#list .thread-row');
  await p.waitForTimeout(1500);
  const { profile } = await cdp.send('Profiler.stop');
  const byId = new Map(profile.nodes.map((n) => [n.id, n]));
  const dt = profile.timeDeltas;
  profile.samples.forEach((id, k) => {
    const n = byId.get(id); const f = n.callFrame;
    if (f.functionName === '(idle)' || f.functionName === '(program)') return;
    const key = `${f.functionName || '(anon)'} ${f.url.replace(/^.*\//, '')}:${f.lineNumber + 1}:${f.columnNumber + 1}`;
    self.set(key, (self.get(key) ?? 0) + (dt[k] ?? 0) / 1000);
    total += (dt[k] ?? 0) / 1000;
  });
  await ctx.close();
}
const top = [...self].sort((a, b2) => b2[1] - a[1]).slice(0, 12);
console.log(`busy ms per run: ${(total / runs).toFixed(0)}`);
for (const [k, v] of top) console.log(`${(v / runs).toFixed(1).padStart(7)} ms  ${k}`);
await b.close();
