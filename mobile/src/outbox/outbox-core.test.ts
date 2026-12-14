import { test } from 'node:test';
import assert from 'node:assert/strict';
import { badge, draftRoute, problemLine, resendRoute, sections, toLine } from './outbox-core.ts';

const f = { id: '1', to: ['a@x.example'], subject: 's', error: 'e', at: 1 };
const s = { id: '2', to: ['b@x.example'], subject: 's', send_at: 2 };
const u = { id: '3', subject: 's' };

test('sections: failed first, empty ones dropped', () => {
  assert.deepEqual(sections({ scheduled: [s], failed: [f], unfiled: [u] }).map((x) => x.key), ['failed', 'scheduled', 'unfiled']);
  assert.deepEqual(sections({ scheduled: [s], failed: [], unfiled: [] }).map((x) => x.key), ['scheduled']);
  assert.deepEqual(sections({ scheduled: [], failed: [], unfiled: [] }), []);
});
test('badge counts failed only', () => {
  assert.equal(badge(undefined), 0);
  assert.equal(badge({ scheduled: [s], failed: [f, f], unfiled: [u] }), 2);
});
test('toLine', () => {
  assert.equal(toLine(['ana@x.example']), 'ana');
  assert.equal(toLine(['Ana Costa <ana@x.example>', 'ben@x.example']), 'Ana, ben');
  assert.equal(toLine(['a@x', 'b@x', 'c@x', 'd@x']), 'a, b +2');
  assert.equal(toLine([]), 'No recipients');
});

test('draftRoute: where a stored draft opens in compose', () => {
  assert.equal(draftRoute('new'), '/compose');
  assert.equal(draftRoute('new:k7'), '/compose?draft=new%3Ak7');
  assert.equal(draftRoute('1234'), '/compose?thread=1234');
  assert.equal(draftRoute('1234:fwd'), '/compose?thread=1234&mode=forward');
  assert.equal(draftRoute('resend:502'), '/compose?resend=502');
});

test('resendRoute opens compose for the failed row', () => {
  assert.equal(resendRoute('502'), '/compose?resend=502');
});

test('problemLine: what the parked change was', () => {
  assert.equal(problemLine({ id: '1', kind: 'labels', add: ['Receipts'], remove: ['Work'], tries: 5, at: 0, subject: 'Invoice' }),
    'Invoice · add Receipts, remove Work');
  assert.equal(problemLine({ id: '2', kind: 'flags', add: ['\\Seen'], remove: [], tries: 5, at: 0 }), 'Mark read');
  assert.equal(problemLine({ id: '3', kind: 'flags', add: [], remove: ['\\Seen'], tries: 5, at: 0, subject: 'Hi' }), 'Hi · mark unread');
  assert.equal(problemLine({ id: '4', kind: 'flags', add: ['\\Flagged'], remove: [], tries: 5, at: 0 }), 'Star');
  assert.equal(problemLine({ id: '5', kind: 'labels', add: [], remove: [], tries: 5, at: 0 }), 'Gmail change');
});
