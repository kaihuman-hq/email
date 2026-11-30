// "Load remote images": un-defer data-src on <img> in the sibling sandboxed iframe's srcdoc.
export function initImages(): void {
  document.addEventListener('click', (e) => {
    const btn = (e.target as Element).closest('button.load-images');
    if (!btn) return;
    const scope = btn.parentElement;
    const frame =
      (btn.nextElementSibling instanceof HTMLIFrameElement ? btn.nextElementSibling : null) ??
      (btn.previousElementSibling instanceof HTMLIFrameElement ? btn.previousElementSibling : null) ??
      scope?.querySelector('iframe') ??
      null;
    if (!frame) return;
    const doc = frame.getAttribute('srcdoc') ?? '';
    const next = doc.replace(/<img\b[^>]*>/gi, (tag) => tag.replace(/\ssrc=("[^"]*"|'[^']*'|[^\s>]+)/gi, '').replace(/\bdata-src=/gi, 'src='));
    frame.removeAttribute('srcdoc');
    frame.setAttribute('srcdoc', next);
    btn.remove();
  });
}

// Sandboxed message frames cannot be measured (no same-origin), so estimate a height from the
// text length and block count the server put on them; the frame still scrolls if it is short.
export function sizeFrames(root: ParentNode): void {
  root.querySelectorAll<HTMLIFrameElement>('iframe[data-chars]').forEach((f) => {
    if (!f.clientWidth) return; // hidden (narrow list view): measure when shown
    const w = Math.max(240, f.clientWidth - 40);
    const chars = Number(f.dataset.chars) || 0;
    const blocks = Number(f.dataset.blocks) || 0;
    const lines = blocks + Math.ceil((chars * 8) / w);
    const rich = f.dataset.rich === '1' ? 640 : 0;
    f.style.height = `${Math.min(4000, Math.max(140, rich, 40 + lines * 25))}px`;
  });
}
