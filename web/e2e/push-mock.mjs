// fix WP-5: Web Push subscribe path with a mocked PushManager (no FCM, headless-safe). Against the mock demo:
//   DEMO_MOCK=1 DEMO_ADDR=127.0.0.1:8097 cargo run --release -p email-server --example demo
//   node web/e2e/push-mock.mjs [base]
// Covers: bell popover push toggle -> pushManager.subscribe(userVisibleOnly, applicationServerKey from
// /notify/settings) -> POST /push/subscribe with the subscription JSON; toggle off -> POST /push/unsubscribe
// + subscription.unsubscribe(); and the service worker's `push` handler fetching /notify/pending.
import { chromium } from 'playwright';
import assert from 'node:assert/strict';

const base = process.argv[2] ?? 'http://127.0.0.1:8097';
const KEY = 'BEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFgDzkrxZJjSgSnfckjBJuBkr3qBUYIHBQFLXYp5Nksh8U';
const b = await chromium.launch({ channel: 'chromium' }).catch(() => chromium.launch());
const ctx = await b.newContext({ viewport: { width: 1280, height: 800 }, permissions: ['notifications'] });
const p = await ctx.newPage();
const posts = [];
await p.route('**/notify/settings', (r) => r.fulfill({ json: { scope: 'important', push: { enabled: true, public_key: KEY, subscriptions: 0 } } }));
await p.route('**/push/subscribe', (r) => { posts.push(['subscribe', r.request().postDataJSON()]); r.fulfill({ json: { ok: true } }); });
await p.route('**/push/unsubscribe', (r) => { posts.push(['unsubscribe', r.request().postDataJSON()]); r.fulfill({ json: { ok: true } }); });
await p.addInitScript(() => {
  // A PushManager that never talks to FCM: one in-memory subscription.
  const calls = { subscribe: [], unsubscribed: 0 };
  let sub = null;
  window.__push = calls;
  Object.defineProperty(ServiceWorkerRegistration.prototype, 'pushManager', {
    configurable: true,
    get: () => ({
      getSubscription: async () => sub,
      subscribe: async (o) => {
        calls.subscribe.push({ userVisibleOnly: o.userVisibleOnly, key: [...new Uint8Array(o.applicationServerKey)].length });
        sub = { endpoint: 'https://push.example/send/abc', toJSON: () => ({ endpoint: 'https://push.example/send/abc', keys: { p256dh: 'p', auth: 'a' } }), unsubscribe: async () => { calls.unsubscribed++; sub = null; return true; } };
        return sub;
      },
    }),
  });
});
await p.goto(base + '/');
await p.waitForSelector('#list .thread-row');
await p.waitForFunction(() => navigator.serviceWorker.controller !== undefined || true);
await p.click('[data-notify]');
await p.waitForSelector('#notify-pop:popover-open');
await p.waitForTimeout(800); // service worker registered + settings loaded
await p.check('[data-np-push]');
await p.waitForFunction(() => window.__push.subscribe.length === 1, null, { timeout: 8000 });
const calls = await p.evaluate(() => window.__push);
assert.equal(calls.subscribe[0].userVisibleOnly, true);
assert.equal(calls.subscribe[0].key, 65, 'applicationServerKey is the 65-byte VAPID public key');
await p.waitForFunction(() => true);
for (let i = 0; i < 40 && !posts.some((x) => x[0] === 'subscribe'); i++) await p.waitForTimeout(100);
const sub = posts.find((x) => x[0] === 'subscribe');
assert.ok(sub, 'POST /push/subscribe sent');
assert.equal(sub[1].endpoint, 'https://push.example/send/abc');
assert.equal(sub[1].keys.auth, 'a');
console.log('ok subscribe');

await p.uncheck('[data-np-push]');
for (let i = 0; i < 40 && !posts.some((x) => x[0] === 'unsubscribe'); i++) await p.waitForTimeout(100);
assert.equal(posts.find((x) => x[0] === 'unsubscribe')?.[1].endpoint, 'https://push.example/send/abc');
await p.waitForFunction(() => window.__push.unsubscribed === 1, null, { timeout: 3000 });
console.log('ok unsubscribe');

// The real worker: deliver a payload-less push and watch it ask /notify/pending.
const pending = [];
await ctx.route('**/notify/pending**', (r) => { pending.push(r.request().url()); r.fulfill({ json: [{ id: 1, title: 'Ana', body: 'Hello', thrid: 5 }] }); });
let sw = ctx.serviceWorkers()[0];
if (!sw) sw = await ctx.waitForEvent('serviceworker', { timeout: 5000 });
const page2 = await ctx.newPage(); // not focused: the worker only skips for a focused visible window
await page2.goto('about:blank');
await sw.evaluate(() => self.dispatchEvent(new PushEvent('push')));
for (let i = 0; i < 50 && !pending.length; i++) await p.waitForTimeout(100);
assert.ok(pending.length >= 1 && /since=\d+/.test(pending[0]), 'worker fetched /notify/pending?since=');
const shown = await sw.evaluate(async () => (await self.registration.getNotifications()).map((n) => n.title));
console.log('ok worker pending fetch; notifications:', JSON.stringify(shown));
await b.close();
