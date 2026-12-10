import { test } from 'node:test';
import assert from 'node:assert/strict';
import { MIN_SHOW, Meter, SHOW_AFTER, busyText, sendStage, stepText } from './progress-core.ts';
import { errorText, stillText } from './progress-text.ts';

test('meter: fast work never shows the bar', () => {
  const m = new Meter();
  assert.equal(m.begin(), SHOW_AFTER);
  assert.equal(m.end(100), 0);
  assert.equal(m.show(250), false);
  assert.equal(m.hide(), false);
});

test('meter: ref-counted, shown work stays MIN_SHOW', () => {
  const m = new Meter();
  m.begin();
  assert.equal(m.begin(), -1);
  assert.equal(m.show(250), true);
  assert.equal(m.show(260), false);
  assert.equal(m.end(300), -1);
  assert.equal(m.end(400), MIN_SHOW - 150);
  assert.equal(m.hide(), true);
});

test('meter: new work during the hide delay keeps the bar', () => {
  const m = new Meter();
  m.begin(); m.show(250); m.end(260);
  assert.equal(m.begin(), -1);
  assert.equal(m.hide(), false);
  assert.equal(m.end(2000), 0);
  assert.equal(m.hide(), true);
});

test('meter: end without begin is ignored', () => {
  assert.equal(new Meter().end(0), -1);
});

test('busyText', () => {
  assert.equal(busyText('Send'), 'Sending…');
  assert.equal(busyText(' Save settings '), 'Saving settings…');
  assert.equal(busyText('Retry'), 'Retrying…');
  assert.equal(busyText('Frobnicate'), null);
  assert.equal(busyText('', null), null);
  assert.equal(busyText('Send', 'Posting…'), 'Posting…');
});

test('stepText and sendStage', () => {
  assert.equal(stepText('Waiting for uploads', 2, 3), 'Waiting for uploads (2 of 3)…');
  assert.equal(stepText('Exporting…'), 'Exporting…');
  assert.equal(stepText('Exporting', 1, 1), 'Exporting…');
  assert.equal(sendStage(1, 3, 4, true), 'Waiting for uploads (1 of 3)…');
  assert.equal(sendStage(3, 3, 4, true), 'Sending to 4 recipients…');
  assert.equal(sendStage(0, 0, 4, false), 'Sending…');
  assert.equal(sendStage(0, 0, 1, true), 'Sending…');
});

test('stillText', () => {
  assert.equal(stillText(9999), '');
  assert.equal(stillText(10_000), 'Still working…');
});

test('errorText', () => {
  assert.match(errorText('network'), /No connection/);
  assert.match(errorText(503), /restarting/);
  assert.equal(errorText(500), 'Server error (500).');
  assert.equal(errorText(new Error('boom')), 'boom');
  assert.equal(errorText(undefined), 'Something went wrong.');
});
