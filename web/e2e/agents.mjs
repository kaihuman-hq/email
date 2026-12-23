// Agent API e2e (agent plan WP-D) against a FRESH mock demo (it changes data: drafts, audit):
//   DEMO_MOCK=1 DEMO_AGENT=1 DEMO_STEPUP=1 DEMO_ADDR=127.0.0.1:8099 <copy of the demo binary>
//   node web/e2e/agents.mjs [base] [--shots]      (builds crates/email-cli on its own)
// Checks: CLI against the demo (whoami, search, list, thread, draft save/get/rm), raw MCP
// (initialize, tools/list = 18 tools, a tool call, bad token, scope refusal, bad args), admin page
// and consent page render (screenshots docs/design/agents/*.png with --shots).
import { chromium } from 'playwright';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdtempSync, writeFileSync, mkdirSync } from 'node:fs';
import { createHash, randomBytes } from 'node:crypto';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const base = process.argv.find((a) => a.startsWith('http')) ?? 'http://127.0.0.1:8099';
const shots = process.argv.includes('--shots');
const TOKEN = 'kmp_demo-agent-test-token-0000000000000000000000';
const fail = [];
const check = (n, ok, info = '') => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${n} ${info}`.trim()); if (!ok) fail.push(n); };

execFileSync('cargo', ['build', '-q', '-p', 'email-cli', '--locked'], { stdio: 'inherit' });
const bin = 'target/debug/email-agent';
const dir = mkdtempSync(join(tmpdir(), 'agents-e2e-'));
const tok = join(dir, 'token');
writeFileSync(tok, TOKEN, { mode: 0o600 });
const cli = (args, file = tok) => spawnSync(bin, args, { env: { PATH: process.env.PATH, EMAIL_AGENT_URL: base, EMAIL_AGENT_TOKEN_FILE: file }, encoding: 'utf8' });
const json = (r) => { try { return JSON.parse(r.stdout); } catch { return null; } };

// ---- CLI
let r = cli(['whoami']);
check('cli whoami', r.status === 0 && json(r)?.scopes?.includes('mail.read'), r.stderr);
check('token never printed', !r.stdout.includes(TOKEN) && !r.stderr.includes(TOKEN));
r = cli(['search', 'project']);
const hits = json(r)?.items ?? [];
check('cli search returns items', r.status === 0 && hits.length > 0, r.stderr);
r = cli(['list', 'needs-answer']);
const li = json(r)?.items ?? [];
check('cli list needs-answer', r.status === 0 && li.length > 0, r.stderr);
r = cli(['thread', String(li[0]?.thread ?? li[0]?.id ?? '')]);
check('cli thread', r.status === 0 && Array.isArray(json(r)?.messages), (r.stderr || '').slice(0, 200));
r = cli(['contacts', 'nora']);
check('cli contacts', r.status === 0, r.stderr);
r = cli(['events', '2026-12-01', '2026-12-31']);
check('cli events', r.status === 0, r.stderr);
r = cli(['draft', 'save', JSON.stringify({ to: ['nora@partner-first.example'], subject: 'e2e draft', body: 'Hello from email-agent' })]);
const saved = json(r);
const did = saved?.draft ?? saved?.id;
check('cli draft save', r.status === 0 && !!did, r.stderr + r.stdout.slice(0, 200));
check('cli draft get', cli(['draft', 'get', String(did)]).status === 0);
check('cli draft list has it', JSON.stringify(json(cli(['draft', 'list']))).includes('e2e draft'));
check('cli draft rm', cli(['draft', 'rm', String(did)]).status === 0);
check('cli bad tool -> exit 1', cli(['call', 'no_such_tool', '{}']).status === 1);
const bad = join(dir, 'bad'); writeFileSync(bad, 'kmp_wrong', { mode: 0o600 });
check('cli wrong token -> exit 3', cli(['whoami'], bad).status === 3);
const loose = join(dir, 'loose'); writeFileSync(loose, TOKEN, { mode: 0o644 });
check('cli loose token file -> exit 2', cli(['whoami'], loose).status === 2);

// ---- raw MCP
const mcp = async (body, token = TOKEN, extra = {}) => {
  const res = await fetch(`${base}/mcp`, { method: 'POST', headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json', accept: 'application/json', ...extra }, body: JSON.stringify(body) });
  return { status: res.status, body: await res.json().catch(() => null) };
};
let m = await mcp({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'e2e', version: '1' } } });
check('mcp initialize', m.status === 200 && m.body?.result?.serverInfo?.name === 'kaihuman-mail');
m = await mcp({ jsonrpc: '2.0', id: 2, method: 'tools/list' });
const names = (m.body?.result?.tools ?? []).map((t) => t.name);
check('mcp tools/list: 12 for a personal token, none of send / organize', names.length === 12 && !names.includes('request_send') && !names.includes('move_thread'), names.join(','));
m = await mcp({ jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'search_mail', arguments: { query: 'project' } } });
check('mcp search_mail', m.status === 200 && !m.body?.result?.isError);
m = await mcp({ jsonrpc: '2.0', id: 4, method: 'tools/call', params: { name: 'move_thread', arguments: { thread: '1', to: 'feed', idem: 'e2e-move-0001' } } });
check('mcp organize refused for a personal token (scope)', JSON.stringify(m.body).includes('insufficient_scope') || m.status === 403, JSON.stringify(m.body).slice(0, 160));
m = await mcp({ jsonrpc: '2.0', id: 5, method: 'tools/call', params: { name: 'get_thread', arguments: { thread: '1', bogus: 1 } } });
check('mcp unknown argument refused', !!(m.body?.result?.isError || m.body?.error));
m = await mcp({ jsonrpc: '2.0', id: 6, method: 'tools/call', params: { name: 'whoami', arguments: {} } }, 'kmp_nope');
check('mcp bad token -> 401', m.status === 401);
const noAuth = await fetch(`${base}/mcp`, { method: 'POST', body: '{}' });
check('mcp no token -> 401', noAuth.status === 401);
const viaQuery = await fetch(`${base}/mcp?access_token=${TOKEN}`, { method: 'POST', body: '{}' });
check('token in query -> 400', viaQuery.status === 400);
const origin = await mcp({ jsonrpc: '2.0', id: 7, method: 'tools/list' }, TOKEN, { origin: 'https://evil.example' });
check('browser Origin -> 403', origin.status === 403);
const get = await fetch(`${base}/mcp`, { headers: { authorization: `Bearer ${TOKEN}` } });
check('GET /mcp -> 405', get.status === 405);

// ---- browser pages
const b = await chromium.launch();
const ctx = await b.newContext({ viewport: { width: 1280, height: 900 } });
const p = await ctx.newPage();
const errors = [];
p.on('pageerror', (e) => errors.push(String(e)));
p.on('console', (c) => { if (c.type() === 'error' && !c.text().startsWith('Failed to load resource')) errors.push(c.text()); });
if (shots) mkdirSync('docs/design/agents', { recursive: true });
const shot = async (name) => { if (shots) await p.screenshot({ path: `docs/design/agents/${name}.png`, fullPage: true }); };

await p.goto(`${base}/security/agents`);
const page = await p.textContent('body');
check('admin page renders', /agent/i.test(page) && (await p.locator('[data-client]').count()) >= 1);
check('admin lists the personal grant', /email-agent \(demo\)/.test(page));
check('admin page shows the audit log', /search_mail|get_thread/.test(page));
await shot('admin');
await p.goto(`${base}/security/agents`, { waitUntil: 'load' });
await p.emulateMedia({ colorScheme: 'dark' });
await shot('admin-dark');
await p.emulateMedia({ colorScheme: 'light' });
await p.setViewportSize({ width: 390, height: 800 });
await shot('admin-phone');
await p.setViewportSize({ width: 1280, height: 900 });

// consent page: needs a client id from the admin page and PKCE
const clientId = await p.getAttribute('[data-client]', 'data-client');
const meta = await (await fetch(`${base}/.well-known/oauth-protected-resource`)).json();
const verifier = randomBytes(32).toString('base64url');
const challenge = createHash('sha256').update(verifier).digest('base64url');
const q = new URLSearchParams({ response_type: 'code', client_id: clientId, redirect_uri: 'https://claude.ai/api/mcp/auth_callback', state: 'e2e-state', code_challenge: challenge, code_challenge_method: 'S256', resource: meta.resource, scope: 'mail.search mail.read' });
// Without "Connect" the client is not waiting: refused.
const early = await p.goto(`${base}/oauth/authorize?${q}`);
check('authorize without Connect refused (403)', early.status() === 403);
await p.goto(`${base}/security/agents`);
await p.locator(`form[action$="/clients/${clientId}/connect"] button`).click();
await p.waitForLoadState('load');
check('Connect opens the pairing window', (await p.locator('[data-connect=open]').count()) >= 1);
await shot('admin-pairing');
await p.goto(`${base}/oauth/authorize?${q}`); // sets the request cookie, then /login (mock: /)
await p.goto(`${base}/oauth/resume`);
const consent = await p.locator('#agent-consent').count();
check('consent page renders', consent === 1, p.url().replace(base, ''));
if (consent) {
  const t = (await p.textContent('#agent-consent')).replace(/\s+/g, ' ');
  check('consent names the client and scopes', /Claude/.test(t) && /mail/i.test(t), t.slice(0, 160));
}
await shot('consent');
await p.emulateMedia({ colorScheme: 'dark' });
await shot('consent-dark');
await p.emulateMedia({ colorScheme: 'light' });
const bodyText = await p.textContent('body');
check('consent shows text', bodyText.trim().length > 0);
// Deny hands back to the redirect URI: Chrome checks the page's CSP `form-action` on that
// redirect, so the consent page must allow exactly the registered origin.
if (consent) {
  let back = '';
  // Redirect hops are not routable: watch requests; fulfil whatever reaches the route.
  p.on('request', (r) => { if (/^https:\/\/claude\.ai\/api\/mcp\/auth_callback/.test(r.url())) back = r.url(); });
  await p.route('https://claude.ai/**', (r) => r.fulfill({ status: 200, body: 'ok' }));
  const cspErr = [];
  p.on('console', (m) => { if (/form-action/.test(m.text())) cspErr.push(m.text()); });
  await p.locator('button[value=deny]').click();
  await p.waitForURL(/claude\.ai/, { timeout: 5000 }).catch(() => {});
  check('Deny returns to the redirect URI (CSP form-action)', /error=access_denied/.test(back) && /iss=/.test(back) && cspErr.length === 0, back || cspErr.join('; ').slice(0, 200));
  await p.unroute('https://claude.ai/**');
}
const evil = await p.goto(`${base}/oauth/authorize?${new URLSearchParams({ ...Object.fromEntries(q), redirect_uri: 'https://evil.example/cb' })}`);
check('unregistered redirect refused', evil.status() === 400);
// ---- help page (v: in-app docs)
{
  const hp = await ctx.newPage();
  await hp.setViewportSize({ width: 1000, height: 900 });
  const res = await hp.goto(`${base}/security/agents/help`);
  const html = await hp.content();
  check('help page renders', res.status() === 200 && (await hp.locator('[data-part]').count()) === 6);
  check('help shows MCP URL, no token', /https?:\/\/[^<\s]+\/mcp</.test(html) && !html.includes(TOKEN) && !/kmp_/.test(html));
  check('help links to admin page', (await hp.locator('a[href="/security/agents"]').count()) > 0);
  await hp.locator('.codeblock [data-copy]').first().click();
  check('help copy button answers', await hp.waitForFunction(() => /Copied|Select/.test(document.querySelector('.codeblock [data-copy]').textContent), null, { timeout: 3000 }).then(() => true, () => false));
  const pg = await p.goto(`${base}/security/agents`);
  check('admin page links to help', pg.ok() && (await p.locator('a[href="/security/agents/help"]').count()) > 0);
  if (shots) {
    mkdirSync('docs/design/agents', { recursive: true });
    await hp.screenshot({ path: 'docs/design/agents/help-light.png', fullPage: true });
    await hp.emulateMedia({ colorScheme: 'dark' });
    await hp.screenshot({ path: 'docs/design/agents/help-dark.png', fullPage: true });
  }
  await hp.close();
}
check('no page errors', errors.length === 0, errors.join('; ').slice(0, 300));
await b.close();
if (fail.length) { console.log(`\n${fail.length} failed`); process.exit(1); }
