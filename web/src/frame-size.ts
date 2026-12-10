import { contentHeight, frameHeight, runaway, type FrameMetrics } from './frame-core.ts';

// Message frames are same-origin but script-free (sandbox without allow-scripts), so the page can
// read their content height: the frame grows to fit and the surrounding pane is the one scroller.
// Until the document loads (or if it cannot be read) a text-length estimate is used.
const watched = new WeakSet<HTMLIFrameElement>();

function estimate(f: HTMLIFrameElement): number {
  const w = Math.max(240, f.clientWidth - 40);
  const chars = Number(f.dataset.chars) || 0;
  const blocks = Number(f.dataset.blocks) || 0;
  const lines = blocks + Math.ceil((chars * 8) / w);
  const rich = f.dataset.rich === '1' ? 640 : 0;
  return Math.min(4000, Math.max(140, rich, 40 + lines * 25));
}

/** Heights set per frame since its document loaded (feedback loop guard, `runaway`). */
const grown = new WeakMap<HTMLIFrameElement, number[]>();

function metrics(f: HTMLIFrameElement): FrameMetrics | null {
  try {
    const w = f.contentWindow;
    const de = f.contentDocument?.documentElement;
    if (!w || !de || !f.contentDocument?.body) return null;
    return { rect: de.getBoundingClientRect().height, scroll: de.scrollHeight, client: de.clientHeight, view: w.innerHeight };
  } catch { return null; /* cross-origin */ }
}

function fit(f: HTMLIFrameElement): void {
  const m = metrics(f);
  // The frame is border-box: its own border sits inside the height we set.
  const edge = m ? Math.max(0, f.offsetHeight - f.clientHeight) : 0;
  const next = frameHeight(contentHeight(m), estimate(f)) + edge;
  const cur = parseFloat(f.style.height) || 0;
  if (m) {
    const hist = grown.get(f) ?? [];
    if (next > cur && runaway([...hist, next])) return; // sized by its own frame (100vh + margin)
    grown.set(f, [...hist, next].slice(-4));
    // Measured: the page is the one scroller, never the frame (no second scrollbar, no wheel
    // swallowed by a 1px overflow). Horizontal scrolling stays for content wider than the frame.
    const de = f.contentDocument?.documentElement;
    if (de && de.style.overflowY !== 'hidden') de.style.overflowY = 'hidden';
  }
  if (Math.abs(next - cur) >= 1) f.style.height = `${next}px`;
}

function watch(f: HTMLIFrameElement): void {
  if (watched.has(f)) return;
  watched.add(f);
  const attach = () => {
    grown.delete(f);
    fit(f);
    const doc = f.contentDocument;
    if (!doc?.documentElement) return;
    // Late images (also inside floats, which do not resize <html>) re-measure on load.
    doc.addEventListener('load', () => fit(f), true);
    if (typeof ResizeObserver !== 'undefined') {
      const ro = new ResizeObserver(() => fit(f));
      ro.observe(doc.documentElement);
      if (doc.body) ro.observe(doc.body);
    }
  };
  f.addEventListener('load', attach);
  if (f.contentDocument?.readyState === 'complete' && f.contentDocument.body) attach();
  // Width changes (window resize, preview pane, a frame shown after it was hidden) re-measure.
  if (typeof ResizeObserver !== 'undefined') {
    let width = f.clientWidth;
    new ResizeObserver(() => {
      if (f.clientWidth === width) return;
      width = f.clientWidth;
      grown.delete(f);
      fit(f);
    }).observe(f);
  }
}

export function sizeFrames(root: ParentNode): void {
  root.querySelectorAll<HTMLIFrameElement>('iframe[data-chars]').forEach((f) => {
    watch(f); // a hidden frame (narrow list view) is measured when its width appears
    if (!f.clientWidth) return;
    if (!f.style.height) f.style.height = `${estimate(f)}px`;
    fit(f);
  });
}
