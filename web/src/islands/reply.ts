// Reply view (v10-a): mode switch (Reply / Reply all / Forward), quote choice, quoted-text
// box and the "What gets sent" line. Markup: server `web/reply_templates.rs`.
import { takeReplySelection } from './actions';
import { type Mode, type Quote, attribution, savedQuote, saveQuote, summary } from './reply-core';

export function replyView(bar: HTMLElement): void {
  const form = bar.closest('form');
  if (!form) return;
  const d = bar.dataset;
  const field = (n: string) => form.querySelector<HTMLInputElement>(`[name=${n}]`);
  const radio = (n: string, v: string) => form.querySelector<HTMLInputElement>(`input[name=${n}][value=${v}]`);
  const box = form.querySelector<HTMLDetailsElement>('[data-quote-box]');
  const ta = box?.querySelector<HTMLTextAreaElement>('textarea');
  const title = box?.querySelector<HTMLElement>('[data-quote-title]');
  const attNote = box?.querySelector<HTMLElement>('[data-att-note]');
  const choice = bar.querySelector<HTMLElement>('[data-quote-choice]');
  const line = form.querySelector<HTMLElement>('[data-send-summary]');
  const tz = field('tz');
  if (tz) tz.value = String(-new Date().getTimezoneOffset());

  const original = ta?.defaultValue ?? '';
  const attr = attribution(new Date(Number(d.ts) * 1000), d.fromName ?? '', d.fromAddr ?? '');
  const mode = (): Mode => (form.querySelector<HTMLInputElement>('input[name=mode]:checked')?.value as Mode) ?? 'reply';
  const quote = (): Quote => (form.querySelector<HTMLInputElement>('input[name=quote]:checked')?.value as Quote) ?? 'below';

  // Field values per mode; a field the user changed is left alone.
  const values = (m: Mode) => ({
    to: m === 'forward' ? '' : m === 'all' ? d.toAll ?? '' : d.toReply ?? '',
    cc: m === 'all' ? d.ccAll ?? '' : '',
    subject: m === 'forward' ? d.subjFwd ?? '' : d.subjRe ?? '',
  });
  let last = mode();

  const render = () => {
    const m = mode();
    const q = quote();
    const fwd = m === 'forward';
    if (choice) choice.hidden = fwd;
    const ib = bar.querySelector<HTMLElement>('[data-act=intro]');
    if (ib) ib.hidden = fwd;
    if (box) box.hidden = !fwd && q === 'none';
    if (title) title.textContent = fwd ? `Forwarded message from ${d.fromName ?? ''}` : q === 'selection' ? `${attr} (selection)` : attr;
    if (attNote) attNote.hidden = !(fwd && d.att === '1');
    if (line) line.textContent = summary(m, q, d.whose ?? '', d.att === '1');
    const h1 = form.querySelector('.pane-title h1');
    if (h1) h1.textContent = fwd ? 'Forward' : m === 'all' ? 'Reply all' : 'Reply';
  };

  bar.addEventListener('change', (e) => {
    const t = e.target as HTMLInputElement;
    if (t.name === 'mode') {
      const m = mode();
      const before = values(last);
      const next = values(m);
      for (const k of ['to', 'cc', 'subject'] as const) {
        const f = field(k);
        if (f && f.value === before[k]) f.value = next[k];
      }
      last = m;
      if (m === 'forward') {
        if (ta && ta.dataset.sel !== undefined && ta.value === ta.dataset.sel) ta.value = original;
        field('to')?.focus();
      }
    } else if (t.name === 'quote') {
      const q = quote();
      saveQuote(q);
      if (ta && ta.dataset.sel !== undefined) ta.value = q === 'selection' ? ta.dataset.sel : original;
    }
    render();
  });

  // Text selected in the thread before pressing r: offer (and pick) "Selection only".
  const sel = takeReplySelection();
  const selOpt = radio('quote', 'selection');
  if (sel && selOpt && ta) {
    selOpt.disabled = false;
    selOpt.closest('[data-sel-opt]')?.removeAttribute('title');
    selOpt.checked = true;
    ta.value = sel;
    ta.dataset.sel = sel;
  } else {
    const q = radio('quote', savedQuote());
    if (q) q.checked = true;
  }
  render();
}
