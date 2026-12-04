// Copy buttons: `[data-copy]` inside `.codeblock` copies the block's <pre> text.
import { toast } from './toast';

document.addEventListener('click', (e) => {
  const btn = (e.target as Element).closest<HTMLElement>('[data-copy]');
  const text = btn?.closest('.codeblock')?.querySelector('pre')?.textContent;
  if (!btn || text == null) return;
  e.preventDefault();
  const done = (ok: boolean) => {
    btn.textContent = ok ? 'Copied' : 'Select + copy';
    window.setTimeout(() => { btn.textContent = 'Copy'; }, 1500);
    if (!ok) toast('Copy failed: select the text and copy it');
  };
  const legacy = () => {
    const sel = window.getSelection();
    const r = document.createRange();
    r.selectNodeContents(btn.closest('.codeblock')!.querySelector('pre')!);
    sel?.removeAllRanges();
    sel?.addRange(r);
    let ok = false;
    try { ok = document.execCommand('copy'); } catch { /* ignore */ }
    done(ok);
  };
  if (navigator.clipboard) navigator.clipboard.writeText(text).then(() => done(true), legacy);
  else legacy();
});
