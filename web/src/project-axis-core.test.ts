import { test } from 'node:test';
import assert from 'node:assert/strict';
import { GAP, PAD, R_MAX, action, decode, edgeLabels, fmtRange, layout, radius, rootRange, ticks, tipText, xOf, zoomRange, type Pt } from './project-axis-core.ts';

const ts = (y: number, m: number, d: number, h = 12, mi = 0): number => new Date(y, m - 1, d, h, mi).getTime() / 1000;

test('decode reads the server encoding (base 36 offsets, thread table, sent sign)', () => {
  const p = decode(1000, '77 99', '0-0 10+1 100+0 bad 5+9');
  assert.deepEqual(p, [
    { at: 1000, sent: false, thr: '77' },
    { at: 1036, sent: true, thr: '99' },
    { at: 1000 + 1296, sent: true, thr: '77' },
  ]);
  assert.deepEqual(decode(0, '', ''), []);
});

test('layout keeps far points apart and maps the range onto the inner width', () => {
  const pts: Pt[] = [{ at: 0, sent: true, thr: 'a' }, { at: 100, sent: false, thr: 'b' }];
  const c = layout(pts, { from: 0, to: 100 }, 400);
  assert.equal(c.length, 2);
  assert.equal(c[0].x, PAD);
  assert.equal(c[1].x, 400 - PAD);
  assert.deepEqual([c[0].sent, c[0].recv, c[1].sent, c[1].recv], [1, 0, 0, 1]);
});

test('layout merges close points into one bigger circle and never overlaps', () => {
  const pts: Pt[] = [];
  for (let i = 0; i < 300; i++) pts.push({ at: Math.floor((i * i * 7919) % 100_000), sent: i % 3 === 0, thr: String(i % 7) });
  pts.sort((a, b) => a.at - b.at);
  for (const w of [320, 700, 1400]) {
    const c = layout(pts, { from: 0, to: 100_000 }, w);
    assert.equal(c.reduce((s, x) => s + x.n, 0), 300);
    for (let i = 1; i < c.length; i++) assert.ok(c[i].x - c[i - 1].x >= c[i].r + c[i - 1].r + GAP - 1e-9, `overlap at ${w}`);
    for (const x of c) assert.ok(x.r <= R_MAX && x.r === radius(x.n));
  }
  const burst = layout([{ at: 10, sent: true, thr: 'a' }, { at: 11, sent: false, thr: 'b' }], { from: 0, to: 100_000 }, 500);
  assert.equal(burst.length, 1);
  assert.deepEqual([burst[0].n, burst[0].sent, burst[0].recv, burst[0].first, burst[0].last, burst[0].thr], [2, 1, 1, 10, 11, 'b']);
});

test('layout skips points outside the range', () => {
  const c = layout([{ at: 5, sent: true, thr: 'a' }, { at: 50, sent: true, thr: 'b' }], { from: 10, to: 60 }, 300);
  assert.equal(c.length, 1);
  assert.equal(c[0].thr, 'b');
});

test('root range ends at now; zoom range = first..last; single mail opens', () => {
  const pts: Pt[] = [{ at: 100, sent: true, thr: 'a' }, { at: 200, sent: false, thr: 'b' }];
  assert.deepEqual(rootRange(pts, 1000), { from: 100, to: 1000 });
  assert.deepEqual(rootRange(pts, 150), { from: 100, to: 200 });
  const [one] = layout(pts.slice(0, 1), { from: 0, to: 1000 }, 300);
  assert.equal(action(one), 'open');
  const [both] = layout(pts, { from: 0, to: 1e9 }, 300);
  assert.equal(action(both), 'zoom');
  assert.deepEqual(zoomRange(both), { from: 100, to: 200 });
  const [same] = layout([{ at: 100, sent: true, thr: 'a' }, { at: 110, sent: true, thr: 'a' }], { from: 0, to: 1e9 }, 300);
  assert.equal(action(same), 'open');
  assert.equal(xOf(5, { from: 5, to: 5 }, 300), 150);
});

test('texts: counts, ranges, edges', () => {
  const now = ts(2026, 12, 10);
  const [c] = layout([{ at: ts(2026, 3, 3), sent: true, thr: 'a' }, { at: ts(2026, 4, 9), sent: false, thr: 'b' }, { at: ts(2026, 4, 9, 13), sent: false, thr: 'b' }], { from: 0, to: 2e9 }, 300);
  assert.deepEqual(tipText(c, now), ['1 sent · 2 received', 'Mar 3 – Apr 9']);
  assert.equal(fmtRange(ts(2025, 3, 3, 9, 10), ts(2025, 3, 3, 14, 5), now), 'Mar 3, 2025, 09:10 – 14:05');
  assert.equal(fmtRange(ts(2026, 3, 3, 14, 5), ts(2026, 3, 3, 14, 5), now), 'Mar 3, 14:05');
  assert.deepEqual(edgeLabels({ from: ts(2026, 7, 1), to: now }, true, now), ['Jul 1', 'Today']);
  assert.deepEqual(edgeLabels({ from: ts(2026, 7, 1, 9), to: ts(2026, 7, 1, 18) }, false, now), ['Jul 1 09:00', 'Jul 1 18:00']);
});

test('ticks pick a unit that keeps labels apart and away from the ends', () => {
  const r = { from: ts(2026, 7, 10), to: ts(2026, 12, 10) };
  const t = ticks(r, 900);
  assert.ok(t.length >= 3, JSON.stringify(t));
  assert.ok(t.every((x, i) => i === 0 || x.x - t[i - 1].x >= 56));
  assert.ok(t.some((x) => x.label === 'Sep'));
  assert.deepEqual(ticks({ from: 0, to: 0 }, 900), []);
  const days = ticks({ from: ts(2026, 3, 1), to: ts(2026, 3, 8) }, 900);
  assert.ok(days.some((x) => x.label === 'Mar 4'), JSON.stringify(days));
});
