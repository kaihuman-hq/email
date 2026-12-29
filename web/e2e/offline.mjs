// Offline (native-feel): the app opens and reads without a connection, own actions and mail
// written offline wait on the device and go out once it is back, sign-out wipes the device.
// Needs a fresh mock demo (it marks mail done and sends a mail).
//   node web/e2e/offline.mjs [base]
import { chromium } from 'playwright';
import assert from 'node:assert/strict';

const base = process.argv[2] ?? 'http://127.0.0.1:8097';
const b = await chromium.launch();
const ctx = await b.newContext();
const p = await ctx.newPage();
const step = (s) => console.log(`· ${s}`);

const queue = () => p.evaluate(() => new Promise((done) => {
  const r = indexedDB.open('mail-offline', 1);
  r.onupgradeneeded = () => r.result.createObjectStore('queue', { keyPath: 'id', autoIncrement: true });
  r.onsuccess = () => {
    const q = r.result.transaction('queue').objectStore('queue').getAll();
    q.onsuccess = () => { r.result.close(); done(q.result.map((i) => ({ kind: i.kind, url: i.url, refused: i.refused }))); };
  };
}));
const ready = async () => {
  await p.waitForSelector('#list .thread-row');
  await p.waitForSelector('[data-island=keys][data-mounted]', { state: 'attached' });
};

await p.goto(`${base}/#needs-answer`);
await ready();
await p.waitForFunction(() => navigator.serviceWorker?.controller, null, { timeout: 30_000 });
// The worker fetches every chunk ahead (precache): wait until the list is in.
await p.waitForFunction(async () => {
  const want = await (await fetch('/assets/files.json')).json();
  const c = await caches.open('app-v1');
  const have = new Set((await c.keys()).map((k) => new URL(k.url).pathname));
  return want.every((f) => have.has(f)) && have.has('/');
}, null, { timeout: 30_000, polling: 500 });
step('code and shell stored on the device');
// The first visit loaded before the worker was in charge: lists are stored from the next load on.
await p.reload();
await ready();

// Read one thread online (stored), and the Feed list.
const plain = '#list .thread-row[data-thrid]:not(.stack-head):visible';
const first = p.locator(plain).filter({ has: p.locator('.subject') }).first();
const firstId = await first.getAttribute('data-thrid');
await first.locator('.subject').click();
await p.waitForSelector(`#pane article[data-thrid="${firstId}"]`);
await p.keyboard.press('Escape');
await p.waitForFunction(() => !document.getElementById('app').classList.contains('has-pane'));

// Offline: the app opens from the device, the read thread opens, an unknown view says so.
await ctx.setOffline(true);
await p.reload();
await ready();
assert.ok(await p.locator(`#list .thread-row[data-thrid="${firstId}"]`).count(), 'stored list shows offline');
await p.locator(`#list .thread-row[data-thrid="${firstId}"] .subject`).click();
await p.waitForSelector(`#pane article[data-thrid="${firstId}"]`);
assert.ok((await p.locator('#pane article h1').first().textContent()).trim(), 'thread text shows');
step('app opens offline; a thread read before opens from the device');
// A reply under that thread, written offline (its form was stored when the thread was read).
await p.keyboard.press('r');
await p.waitForSelector('#pane #reply-slot #compose textarea[name=body]');
await p.fill('#pane #reply-slot #compose textarea[name=body]', 'Reply written offline.');
await p.keyboard.press('Control+Enter');
await p.waitForFunction(() => /waits for a connection/.test(document.querySelector('#toast-root')?.textContent ?? ''));
assert.ok((await queue()).some((i) => i.kind === 'send'), 'reply queued');
step('a reply written offline waits on the device');
await p.waitForTimeout(300);
if (await p.evaluate(() => document.getElementById('app').classList.contains('has-pane'))) await p.keyboard.press('Escape');
await p.waitForFunction(() => !document.getElementById('app').classList.contains('has-pane'));

// An action offline waits in the queue; the row leaves at once.
const row = p.locator(plain).filter({ has: p.locator('.subject') }).first();
const doneId = await row.getAttribute('data-thrid');
await row.hover();
await p.keyboard.press('e');
await p.waitForFunction((id) => !document.querySelector(`#list .thread-row[data-thrid="${id}"]:not(.leaving)`), doneId);
await p.waitForFunction(async () => (await new Promise((done) => {
  const r = indexedDB.open('mail-offline', 1);
  r.onsuccess = () => { const q = r.result.transaction('queue').objectStore('queue').count(); q.onsuccess = () => { r.result.close(); done(q.result); }; };
  r.onerror = () => done(0);
})) >= 1, null, { timeout: 5000 });
// (A thread opened from a stored copy also queues its read mark.)
assert.equal((await queue()).at(-1).url, `/threads/${doneId}/container`);
step('Done offline: the row leaves, the move waits on the device');

// Mail written offline: queued with its one-time key, the form closes, undo is offered.
await p.keyboard.press('c');
await p.waitForSelector('#pane #compose');
await p.fill('#compose input[name=to]', 'offline-test@example.com');
await p.fill('#compose input[name=subject]', 'Written offline');
await p.fill('#compose textarea[name=body]', 'This mail was written without a connection.');
await p.keyboard.press('Control+Enter');
await p.waitForFunction(() => /waits for a connection/.test(document.querySelector('#toast-root')?.textContent ?? ''));
const q = await queue();
assert.equal(q.filter((i) => i.kind === 'send').length, 2);
assert.equal(await p.locator('#pane #compose').count(), 0, 'form closed');
step('Send offline: the mail waits on the device ("waits for a connection")');

// Undo before the connection is back: the mail leaves the queue and the form comes back.
await p.keyboard.press('c');
await p.waitForSelector('#pane #compose');
await p.fill('#compose input[name=to]', 'undo-test@example.com');
await p.fill('#compose input[name=subject]', 'Undone offline');
await p.fill('#compose textarea[name=body]', 'Never sent.');
await p.keyboard.press('Control+Enter');
await p.waitForFunction(() => /waits for a connection/.test(document.querySelector('#toast-root')?.textContent ?? ''));
await p.locator('#toast-root button').first().click();
await p.waitForSelector('#pane #compose');
assert.equal(await p.inputValue('#compose input[name=subject]'), 'Undone offline');
assert.equal((await queue()).filter((i) => i.kind === 'send').length, 2, 'the undone mail left the queue');
await p.keyboard.press('Escape');
step('undo of a waiting mail gives the form back and takes it off the queue');

let sends = 0;
p.on('response', (r) => { if (r.request().method() === 'POST' && new URL(r.url()).pathname === '/send' && r.status() === 200) sends++; });
// Back online: both go out in order; the mail gets its normal "Sending… Undo" note.
await ctx.setOffline(false);
await p.evaluate(() => dispatchEvent(new Event('online')));
await p.waitForFunction(() => document.querySelector('#toast-root [data-outbox-id]'), null, { timeout: 20_000 });
await p.waitForFunction(async () => (await new Promise((done) => {
  const r = indexedDB.open('mail-offline', 1);
  r.onsuccess = () => { const q = r.result.transaction('queue').objectStore('queue').count(); q.onsuccess = () => { r.result.close(); done(q.result); }; };
})) === 0, null, { timeout: 20_000 });
// The Done list can lag the move's answer by a moment: ask again for up to 5 s.
let done = '';
for (let i = 0; i < 20 && !done.includes(`data-thrid="${doneId}"`); i++) {
  if (i) await p.waitForTimeout(250);
  done = await p.evaluate(async () => (await fetch('/containers/done', { headers: { 'HX-Request': 'true' } })).text());
}
assert.ok(done.includes(`data-thrid="${doneId}"`), 'the queued Done reached the server');
assert.equal(sends, 2, 'the reply and the new mail reached the server outbox');
step('online again: the move and the mail were sent, in order');

// Sign-out wipes what is stored on the device (`Clear-Site-Data`).
await p.evaluate(() => fetch('/logout', { method: 'POST', headers: { 'HX-Request': 'true' } }));
// The mock demo stays signed in, so the page may store new copies right away: check that the
// copies from before are gone.
const left = await p.evaluate(async (id) => ({
  thread: !!(await caches.match(`/threads/${id}`)),
  dbs: (await indexedDB.databases()).map((d) => d.name),
}), firstId);
assert.equal(left.thread, false, 'stored thread wiped');
assert.ok(!left.dbs.includes('mail-offline'), 'queue wiped');
step('sign-out wipes stored mail and the queue');

await b.close();
console.log('offline: all checks passed');
