import test from 'node:test';
import assert from 'node:assert/strict';
import { contentHeight, frameHeight, runaway } from './frame-core.ts';

test('measured height wins, rounded up', () => assert.equal(frameHeight(412.2, 140), 413));
test('falls back to the estimate', () => {
  assert.equal(frameHeight(null, 140), 140);
  assert.equal(frameHeight(0, 140), 140);
  assert.equal(frameHeight(NaN, 140), 140);
});
test('capped', () => assert.equal(frameHeight(1e6, 1), 100000));

// Document metrics: rect = <html> box height, scroll / client = its scrollHeight / clientHeight,
// view = the frame's inner height (client is smaller by the horizontal scrollbar).
test('content height: box height when nothing overflows (frame can shrink)', () => {
  assert.equal(contentHeight({ rect: 600.2, scroll: 900, client: 900, view: 900 }), 601);
});
test('content height: overflow beyond the box (floats, 100% wrappers, subpixel) counts', () => {
  assert.equal(contentHeight({ rect: 2146, scroll: 2147, client: 2146, view: 2146 }), 2147);
  assert.equal(contentHeight({ rect: 900, scroll: 1500, client: 900, view: 900 }), 1500);
});
test('content height: a horizontal scrollbar adds its height', () => {
  // 640px table in a 300px frame: scrollbar of 15px; content 2144 must stay fully visible.
  assert.equal(contentHeight({ rect: 2143, scroll: 2144, client: 2128, view: 2143 }), 2159);
  // Next pass with the bigger frame is stable.
  assert.equal(contentHeight({ rect: 2144, scroll: 2144, client: 2144, view: 2159 }), 2159);
});
test('content height: unreadable metrics give null', () => {
  assert.equal(contentHeight(null), null);
  assert.equal(contentHeight({ rect: NaN, scroll: 1, client: 1, view: 1 }), null);
});
test('grow guard: stops a frame that grows by the same step again and again (100vh + margin)', () => {
  assert.equal(runaway([500, 532, 564, 596]), true);
  assert.equal(runaway([500, 532, 564]), false);
  assert.equal(runaway([500, 900, 1300, 1310]), false);
  assert.equal(runaway([600, 568, 536, 504]), false);
});
