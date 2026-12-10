// Height of a message frame: the measured content height when the document is readable
// (frames are same-origin but script-free), else the text-length estimate.
export function frameHeight(measured: number | null | undefined, estimate: number): number {
  if (typeof measured === 'number' && Number.isFinite(measured) && measured > 0) return Math.min(100000, Math.ceil(measured));
  return estimate;
}

/** Metrics of a frame document: `rect` = `<html>` box height, `scroll` / `client` = its
 * scrollHeight / clientHeight, `view` = the frame's inner height. */
export interface FrameMetrics { rect: number; scroll: number; client: number; view: number }

/** Height the frame needs so its document never scrolls vertically: the `<html>` box (lets the
 * frame shrink), or the scroll height when content overflows that box (floats, 100% / vh
 * wrappers, subpixel rounding), plus the horizontal scrollbar a too-wide table brings. */
export function contentHeight(m: FrameMetrics | null | undefined): number | null {
  if (!m || ![m.rect, m.scroll, m.client, m.view].every(Number.isFinite)) return null;
  const content = m.scroll > m.client ? Math.max(m.scroll, m.rect) : m.rect;
  const bar = Math.max(0, m.view - m.client);
  return Math.ceil(content + bar);
}

/** Feedback loop guard: heights set one after another that keep growing by the same step
 * (content sized by the frame itself, e.g. `100vh` plus a margin) must stop growing. */
export function runaway(heights: readonly number[]): boolean {
  if (heights.length < 4) return false;
  const h = heights.slice(-4);
  const d = h[1] - h[0];
  return d > 0 && Math.abs(h[2] - h[1] - d) <= 1 && Math.abs(h[3] - h[2] - d) <= 1;
}
