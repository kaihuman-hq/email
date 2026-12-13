// Regenerates mobile/fixtures/*.json (the "Try the demo" data) from a FRESH mock demo's /api/v1.
//
//   DEMO_MOCK=1 <demo binary>            # cargo build --release -p email-server --example demo
//   node mobile/scripts/fixtures.mjs http://127.0.0.1:8099
//   (cd mobile && node --test src/*-core.test.ts src/*/*-core.test.ts)   # shapes must still parse
//
// A test failure after regenerating is a shape difference between /api/v1 and the app's types:
// report it (S1 or the plan, section 3), do not patch the fixture by hand.
import { writeFileSync } from 'node:fs';

const base = (process.argv[2] || 'http://127.0.0.1:8099').replace(/\/$/, '') + '/api/v1';
const out = new URL('../fixtures/', import.meta.url);

async function get(path) {
  const r = await fetch(base + path, { headers: { Authorization: 'Bearer mock' } });
  if (!r.ok) throw new Error(`${path}: ${r.status}`);
  return r.json();
}
const save = (name, data) => { writeFileSync(new URL(`${name}.json`, out), JSON.stringify(data, null, 2) + '\n'); console.log('wrote', name); };

save('home', await get('/home?tzo=0'));
save('identities', await get('/identities'));
for (const v of ['needs-answer', 'feed', 'done']) save(`list-${v}`, await get(`/list/${v}`));
save('screener', await get('/screener'));
save('thread-1', await get('/threads/10'));
save('thread-html', await get('/threads/6200'));
save('search', await get('/search?q=review'));
