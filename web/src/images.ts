// "Load remote images": un-defer data-src on <img> in the sandboxed iframe's srcdoc.
const KEY = 'img-senders';
const senders = (): string[] => {
  try { return JSON.parse(localStorage.getItem(KEY) ?? '[]') as string[]; } catch { return []; }
};

export interface ElLike {
  getAttribute(n: string): string | null;
  setAttribute(n: string, v: string): void;
  removeAttribute(n: string): void;
}
export interface DocLike {
  querySelectorAll(sel: string): Iterable<ElLike>;
  querySelector(sel: string): ElLike | null;
  serialize(): string;
}

const domParse = (html: string): DocLike => {
  const d = new DOMParser().parseFromString(html, 'text/html');
  return {
    querySelectorAll: (sel) => d.querySelectorAll(sel),
    querySelector: (sel) => d.querySelector(sel),
    serialize: () => `<!doctype html>${d.documentElement.outerHTML}`,
  };
};

/** Rebuild a message srcdoc with blocked images loaded: https `data-src` becomes `src`, the frame CSP allows https images. */
export function unblockImages(doc: string, parse: (html: string) => DocLike = domParse): string {
  const d = parse(doc);
  for (const img of d.querySelectorAll('img[data-src]')) {
    const url = img.getAttribute('data-src') ?? '';
    img.removeAttribute('data-src');
    if (/^https:\/\//i.test(url.trim())) img.setAttribute('src', url.trim());
  }
  const csp = d.querySelector('meta[http-equiv="Content-Security-Policy"]');
  csp?.setAttribute('content', (csp.getAttribute('content') ?? '').replace(/img-src [^;]*/i, "img-src data: 'self' https:"));
  return d.serialize();
}

function loadFrame(box: Element): void {
  const frame = box.querySelector('iframe');
  if (!frame) return;
  const doc = frame.getAttribute('srcdoc') ?? '';
  const next = unblockImages(doc);
  frame.removeAttribute('srcdoc');
  frame.setAttribute('srcdoc', next);
  box.querySelector('.img-banner')?.remove();
  // Toolbar button goes once nothing is blocked any more.
  const art = box.closest('article');
  if (art && !art.querySelector('.img-banner')) art.querySelector('[data-act=load-images]')?.remove();
}

/** Load blocked images in the open thread (or the preview pane); returns whether any were blocked. */
export function loadVisibleImages(): boolean {
  // A closed thread can linger in #pane while the quick preview is open: use what is on screen.
  const shown = (el: Element | null) => (el && el.getClientRects().length ? el : null);
  const scope = shown(document.querySelector('#preview article')) ?? shown(document.querySelector('#pane article[data-thrid]'));
  const boxes = [...(scope?.querySelectorAll('.msg-frame:has(.img-banner)') ?? [])];
  boxes.forEach(loadFrame);
  return boxes.length > 0;
}

/** Auto-load for senders the user opted in ("always from this sender"). */
export function autoLoadImages(root: ParentNode): void {
  const ok = senders();
  if (!ok.length) return;
  root.querySelectorAll('.msg-frame:has(.img-banner)').forEach((box) => {
    const who = box.querySelector('iframe')?.dataset.sender ?? '';
    if (ok.includes(who)) loadFrame(box);
  });
}

export function initImages(): void {
  document.addEventListener('click', (e) => {
    const el = e.target as Element;
    const always = el.closest<HTMLElement>('button.load-images-always');
    const btn = always ?? el.closest('button.load-images');
    if (!btn) return;
    const box = btn.closest('.msg-frame');
    if (!box) return;
    if (always?.dataset.sender) {
      try { localStorage.setItem(KEY, JSON.stringify([...new Set([...senders(), always.dataset.sender])])); } catch { /* storage off */ }
    }
    loadFrame(box);
  });
}

// Frame sizing lives in its own chunk (`frame-size.ts`); calls before it loads are replayed.
let sizer: ((root: ParentNode) => void) | undefined;
const pending = new Set<ParentNode>();
export function sizeFrames(root: ParentNode): void {
  if (sizer) { sizer(root); return; }
  if (pending.size === 0) {
    import('./frame-size').then((m) => {
      sizer = m.sizeFrames;
      pending.forEach((r) => sizer!(r));
      pending.clear();
    }, () => pending.clear());
  }
  pending.add(root);
}
