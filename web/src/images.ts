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
