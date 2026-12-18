import { test } from 'node:test';
import assert from 'node:assert/strict';
import { afterSend, composeUrl, escStep, replyPlace, replyScroll, restorePlace } from './reply-slot-core.ts';

test('reply goes to the slot of the open thread, else opens it first; forward keeps the pane', () => {
  assert.equal(replyPlace('reply', '7', '7'), 'slot');
  assert.equal(replyPlace('all', '7', '7'), 'slot');
  assert.equal(replyPlace('reply', '7', null), 'open-then-slot');
  assert.equal(replyPlace('reply', '7', '3'), 'open-then-slot');
  assert.equal(replyPlace('forward', '7', '7'), 'pane');
  assert.equal(replyPlace('forward', '7', null), 'pane');
});

test('undo puts the form into the slot only while its thread is open', () => {
  assert.equal(restorePlace('7', '7', true), 'slot');
  assert.equal(restorePlace('7', '8', true), 'pane');
  assert.equal(restorePlace('7', null, false), 'pane');
  assert.equal(restorePlace('7', '7', false), 'pane');
  assert.equal(restorePlace('', null, false), 'pane');
});

test('Esc closes the inline form first, then the reader', () => {
  assert.equal(escStep(true, true), 'form');
  assert.equal(escStep(false, true), 'reader');
  assert.equal(escStep(false, false), 'none');
});

test('after send: stay drops the inline form, done / waiting advance, pane forms go back', () => {
  assert.equal(afterSend(true, 'stay', '7'), 'drop');
  assert.equal(afterSend(true, 'done', '7'), 'advance');
  assert.equal(afterSend(true, 'waiting', '7'), 'advance');
  assert.equal(afterSend(false, 'stay', '7'), 'back');
  assert.equal(afterSend(false, '', ''), 'back');
});

test('compose URL', () => {
  assert.equal(composeUrl('7', 'reply', true), '/compose?thread=7&inline=1');
  assert.equal(composeUrl('7', 'all', true), '/compose?thread=7&mode=all&inline=1');
  assert.equal(composeUrl('7', 'forward', false), '/compose?thread=7&mode=forward');
});

test('scroll: Send in view, but the mail above keeps its share of the screen', () => {
  // Short form: bottom-aligned.
  assert.equal(replyScroll(1000, 300, 700, 200), 600);
  // Tall form: the slot top stays 200 px below the scroller top (the mail shows above it).
  assert.equal(replyScroll(1000, 650, 700, 200), 800);
  // Small screen: keep at most a third of the view.
  assert.equal(replyScroll(1000, 650, 450, 200), 850);
  // Nothing to scroll.
  assert.equal(replyScroll(100, 200, 700, 200), 0);
});

import { reloadKeeps } from './reply-slot-core.ts';
test('a live reload of the open thread keeps an inline reply of that thread (fix WP-2)', () => {
  assert.equal(reloadKeeps(null, '7'), 'reload');
  assert.equal(reloadKeeps({ inline: true, thread: '7' }, '7'), 'carry');
  assert.equal(reloadKeeps({ inline: true, thread: '8' }, '7'), 'skip');
  assert.equal(reloadKeeps({ inline: false, thread: '7' }, '7'), 'skip');
});

import { quoteOpen } from './reply-slot-core.ts';
test('quote card: an inline reply opens it closed, the full editor open (compose WP-2)', () => {
  assert.equal(quoteOpen(true), false);
  assert.equal(quoteOpen(false), true);
});
