// Regenerates mobile/fixtures/*.json (the "Try the demo" data) from a FRESH mock demo's /api/v1.
//
//   DEMO_MOCK=1 <demo binary>            # cargo build --release -p email-server --example demo
//   node mobile/scripts/fixtures.mjs http://127.0.0.1:8099 --check    # shapes of every route, writes nothing
//   node mobile/scripts/fixtures.mjs http://127.0.0.1:8099 --out=/tmp/fx
//   node mobile/scripts/fixtures.mjs http://127.0.0.1:8099            # overwrite mobile/fixtures
//
// mobile/fixtures is a curated set ("Dinner on Friday?", ids 1001…) that the fixture back end and its
// core tests are written against; it is NOT the demo's data. Use --check (CI-like) to prove the live
// /api/v1 answers pass the same checkers, and overwrite only on purpose.
//   (cd mobile && node --test src/*-core.test.ts src/*/*-core.test.ts)   # shapes must still parse
//
// A test failure after regenerating is a shape difference between /api/v1 and the app's types:
// report it (S1 or the plan, section 3), do not patch the fixture by hand.
import { writeFileSync } from 'node:fs';
import { checkerFor } from '../src/api/check-core.ts';

// --out=<dir>: write elsewhere (shape check of a fresh demo without touching the curated set).
const outArg = process.argv.find((a) => a.startsWith('--out='));
const base = (process.argv.find((a, i) => i > 1 && !a.startsWith('--')) || 'http://127.0.0.1:8099').replace(/\/$/, '') + '/api/v1';
const out = outArg ? new URL(`file://${outArg.slice(6).replace(/\/?$/, '/')}`) : new URL('../fixtures/', import.meta.url);

async function get(path) {
  const r = await fetch(base + path, { headers: { Authorization: 'Bearer mock' } });
  if (!r.ok) throw new Error(`${path}: ${r.status}`);
  return r.json();
}
// --check: only run the app's shape checkers (src/api/check-*-core.ts) on the live answers, write nothing.
const CHECK = process.argv.includes('--check');
let problems = 0;
const save = (name, data) => {
  if (CHECK) {
    const p = checkerFor(`${name}.json`)(data);
    problems += p.length;
    console.log(p.length ? `FAIL ${name}\n  ${p.slice(0, 5).join('\n  ')}` : `ok   ${name}`);
    return;
  }
  writeFileSync(new URL(`${name}.json`, out), JSON.stringify(data, null, 2) + '\n');
  console.log('wrote', name);
};

save('home', await get('/home?tzo=0'));
save('identities', await get('/identities'));
for (const v of ['needs-answer', 'feed', 'done']) save(`list-${v}`, await get(`/list/${v}`));
// Sent view: rows carry `to` (checked, never written: the curated set has its own sent threads).
if (CHECK) save('list-sent', await get('/list/sent'));
save('screener', await get('/screener'));
save('thread-1', await get('/threads/10'));
save('thread-html', await get('/threads/6200'));
save('search', await get('/search?q=review'));
// v2 (mobile2 plan, section 3): triage + manage routes.
save('config', await get('/config'));
save('thread-invite', await get('/threads/390'));
save('activity', await get('/activity?tzo=0&range=7d'));
const projects = await get('/projects');
save('projects', projects);
const contacts = {};
for (const p of projects.items.slice(0, 3)) contacts[p.name] = (await get(`/projects/contacts?p=${encodeURIComponent(p.name)}`)).items;
save('project-contacts', contacts);
save('rules', await get('/rules'));
save('sender-rules', await get('/sender-rules'));
save('outbox', await get('/outbox'));
save('agenda', await get('/agenda?tzo=0&days=14'));
save('signatures', await get('/signatures'));
// inbox zero (zero plan section 5): checked only, the fixture back end has its own demo Sweep.
if (CHECK) { save('sweep', await get('/sweep?tzo=0')); save('suggestions', await get('/suggestions')); }
if (CHECK) { console.log(problems ? `${problems} shape problem(s)` : 'all shapes ok'); process.exit(problems ? 1 : 0); }
