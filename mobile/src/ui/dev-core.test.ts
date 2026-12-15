import assert from 'node:assert/strict';
import test from 'node:test';
import { rowChips, rowHead } from './dev-core.ts';

const base = {
  from: { name: 'GitHub', addr: 'notifications@github.com', mine: false },
  subject: '[acme/api] Add retries (PR #482)', labels: [] as string[], att: false, needs: false,
  state: { todo: false, aside: false, muted: false },
};

test('dev rows: source and repo as sender, ref apart from the title', () => {
  const h = rowHead({ ...base, dev: { source: 'github', repo: 'acme/api', kind: 'pr', status: 'merged', ref: '#482', title: 'Add retries', status_label: 'Merged' } });
  assert.deepEqual(h, { sender: 'GitHub · acme/api', ref: '#482', subject: 'Add retries' });
  const n = rowHead({ ...base, from: { name: 'npm', addr: 'support@npmjs.com', mine: false }, subject: 'x',
    dev: { source: 'npm', kind: 'package', status: 'passed', ref: '2.0.1', title: '@acme/ui' } });
  assert.deepEqual(n, { sender: 'npm', ref: '2.0.1', subject: '@acme/ui' });
  const c = rowHead({ ...base, dev: { source: 'crates', kind: 'package', status: 'passed', title: 'foo' } });
  assert.equal(c.sender, 'crates.io');
});

test('plain rows keep name, subject and "You"', () => {
  assert.deepEqual(rowHead({ ...base, from: { name: 'Ann', addr: 'a@x', mine: false }, subject: '' }),
    { sender: 'Ann', subject: '(no subject)' });
  assert.equal(rowHead({ ...base, from: { name: 'Me', addr: 'me@x', mine: true } }).sender, 'You');
  // a dev title that is empty falls back to the subject
  assert.equal(rowHead({ ...base, dev: { source: 'github', kind: 'other', status: 'info', title: '' } }).subject, base.subject);
});

test('chips: needs wording beats status; status tones', () => {
  const d = { source: 'github', repo: 'a/b', kind: 'ci', status: 'failed', title: 'CI', needs: 'CI failed', status_label: 'Failed' };
  assert.deepEqual(rowChips({ ...base, needs: true, dev: d }), [{ text: 'CI failed', tone: 'acc' }]);
  assert.deepEqual(rowChips({ ...base, dev: d }), [{ text: 'Failed', tone: 'bad' }]);
  assert.deepEqual(rowChips({ ...base, dev: { ...d, status: 'merged', status_label: 'Merged', needs: undefined } }),
    [{ text: 'Merged', tone: 'merged' }]);
  assert.deepEqual(rowChips({ ...base, dev: { ...d, status: 'passed', status_label: 'Published', needs: undefined } }),
    [{ text: 'Published', tone: 'ok' }]);
  assert.deepEqual(rowChips({ ...base, needs: true }), [{ text: 'Needs you', tone: 'acc' }]);
});

test('chips: invite, warning, category, projects, delete-on, labels (+N, no schedule labels)', () => {
  const t = {
    ...base, subject: 's',
    invite: { kind: 'invite', when: 'Thu 10 Dec 14:00', answer: 'yes' },
    warn: 'Links go elsewhere', category: 'finance', projects: ['Acme'],
    state: { ...base.state, delete_on: '2027-03-14' },
    labels: ['To be deleted', 'Delete/2027-03-14', 'Bills', 'Tax', 'Home'],
  };
  assert.deepEqual(rowChips(t), [
    { text: 'Invite · Thu 10 Dec 14:00 · Going', tone: 'acc', icon: 'today' },
    { text: 'Double-check', tone: 'warn' },
    { text: 'Finance', tone: 'quiet' },
    { text: 'Acme', tone: 'quiet' },
    { text: 'Deletes 14 Mar', tone: 'bad' },
    { text: 'Bills', tone: 'label' },
    { text: 'Tax', tone: 'label' },
    { text: '+1', tone: 'label' },
  ]);
  assert.deepEqual(rowChips({ ...base, invite: { kind: 'reply', answer: 'no' } }), [{ text: 'Reply · Not going', tone: 'quiet', icon: 'today' }]);
  assert.deepEqual(rowChips({ ...base, invite: { kind: 'cancelled' } }), [{ text: 'Cancelled', tone: 'bad', icon: 'today' }]);
});
