import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseTip, place, tipDelay } from './tooltip-core.ts';

test('a key in brackets becomes the tip key', () => {
  assert.deepEqual(parseTip('Compose (c)'), { text: 'Compose', key: 'C' });
  assert.deepEqual(parseTip('Delete (#)'), { text: 'Delete', key: '#' });
  assert.deepEqual(parseTip('Settings (g p)'), { text: 'Settings', key: 'g p' });
  assert.deepEqual(parseTip('Keyboard shortcuts (?)'), { text: 'Keyboard shortcuts', key: '?' });
  assert.deepEqual(parseTip('Overview: four lists at once (g o).'), { text: 'Overview: four lists at once', key: 'g o' });
  assert.deepEqual(parseTip('To do: follow-ups (t, g t).'), { text: 'To do: follow-ups', key: 'T, g t' });
  assert.deepEqual(parseTip('Add to project (Shift+P)'), { text: 'Add to project', key: 'Shift P' });
  assert.deepEqual(parseTip('Clear selection (Esc)'), { text: 'Clear selection', key: 'Esc' });
});

test('brackets that are not a key stay in the text', () => {
  assert.deepEqual(parseTip('Feed: newsletters (to read at leisure)'), { text: 'Feed: newsletters (to read at leisure)', key: '' });
  assert.deepEqual(parseTip('Menu'), { text: 'Menu', key: '' });
  assert.deepEqual(parseTip('2 messages (1 unread)'), { text: '2 messages (1 unread)', key: '' });
  assert.deepEqual(parseTip('Delete in… (schedule deletion)'), { text: 'Delete in… (schedule deletion)', key: '' });
  assert.deepEqual(parseTip('Weekly sync (moved)'), { text: 'Weekly sync (moved)', key: '' });
});

test('the tip is quick right after another one', () => {
  assert.equal(tipDelay(1000, 1200), 0);
  assert.equal(tipDelay(1300, 1200), 450);
});

test('the tip sits below its anchor, above near the bottom, and on screen', () => {
  assert.deepEqual(place({ top: 10, bottom: 40, left: 100, width: 40 }, 60, 24, 1000, 800), { x: 90, y: 46 });
  assert.deepEqual(place({ top: 770, bottom: 796, left: 100, width: 40 }, 60, 24, 1000, 800), { x: 90, y: 740 });
  assert.deepEqual(place({ top: 10, bottom: 40, left: 0, width: 20 }, 60, 24, 1000, 800).x, 4);
  assert.deepEqual(place({ top: 10, bottom: 40, left: 990, width: 10 }, 60, 24, 1000, 800).x, 936);
});
