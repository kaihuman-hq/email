// Copy buttons: `[data-copy]` inside `.codeblock` copies the block's <pre> text.
// A chunk: `main.ts` imports it on the first click of a copy button.
import { toast } from './toast';

export function copyFrom(btn: HTMLElement): void {
  const text = btn.closest('.codeblock')?.querySelector('pre')?.textContent;
  if (text == null) return;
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
}
