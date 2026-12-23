// Reply view (v10-a): mode switch (Reply / Reply all / Forward), quote choice, quoted-text
// box and the "What gets sent" line. Markup: server `web/reply_templates.rs`.
import { takeReplySelection } from './actions';
import { type Mode, type Quote, attribution, savedQuote, saveQuote, summary } from './reply-core';
import { quoteOpen } from '../reply-slot-core';

export function replyView(bar: HTMLElement): void {
  const form = bar.closest('form');
  if (!form) return;
  const d = bar.dataset;
  const field = (n: string) => form.querySelector<HTMLInputElement>(`[name=${n}]`);
  const radio = (n: string, v: string) => form.querySelector<HTMLInputElement>(`input[name=${n}][value=${v}]`);
  const box = form.querySelector<HTMLDetailsElement>('[data-quote-box]');
  const ta = box?.querySelector<HTMLTextAreaElement>('textarea');
  const title = box?.querySelector<HTMLElement>('[data-quote-title]');
  // The quote choice sits in the reply bar (old markup) or the quote card head (`.cx-quote`, compose WP-2).
  const choice = form.querySelector<HTMLElement>('[data-quote-choice]');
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
  // The card title from the server ("Maya wrote · 6:07 PM", also on a form opened as Forward);
  // the long attribution for old markup.
  const said = title?.dataset.said || (last !== 'forward' && title?.textContent) || attr;

  const render = () => {
    const m = mode();
    const q = quote();
    const fwd = m === 'forward';
    if (choice) choice.hidden = fwd;
    const ib = bar.querySelector<HTMLElement>('[data-act=intro]');
    if (ib) ib.hidden = fwd;
    if (box) box.hidden = !fwd && q === 'none';
    if (title) title.textContent = fwd ? `Forwarded message from ${d.fromName ?? ''}` : q === 'selection' ? `${said} (selection)` : said;
    if (line) line.textContent = summary(m, q, d.whose ?? '', d.att === '1');
    const h1 = form.querySelector('.pane-title h1');
    if (h1) h1.textContent = fwd ? 'Forward' : m === 'all' ? 'Reply all' : 'Reply';
  };

  form.addEventListener('change', (e) => {
    const t = e.target as HTMLInputElement;
    if (t.name !== 'mode' && t.name !== 'quote') return;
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
  quoteCard(form);
}

/** Quote card (compose WP-2, `.cx-quote`): open per `quoteOpen`, the quoted text reads as text
 * (auto height, clamped to 6 lines by CSS) with a "Show all" button that lifts the clamp. No-op
 * without the card (old markup). */
function quoteCard(form: HTMLFormElement): void {
  const card = form.querySelector<HTMLElement>('.cx-quote');
  const box = card?.querySelector<HTMLDetailsElement>('[data-quote-box]');
  const ta = box?.querySelector<HTMLTextAreaElement>('textarea[name=quote_body]');
  if (!card || !box || !ta) return;
  // By place, not class: htmx's settle gives a swapped-in `#compose` the old form's class for a moment.
  box.open = quoteOpen(!!form.closest('#reply-slot'));
  let all = card.querySelector<HTMLButtonElement>('[data-cx-quote-all]');
  if (!all) {
    all = Object.assign(document.createElement('button'), { type: 'button', className: 'btn btn-ghost btn-sm cx-quote-all', textContent: 'Show all' });
    all.dataset.cxQuoteAll = '';
    ta.after(all);
  }
  const btn = all;
  const fit = () => {
    if (!box.open) return;
    ta.style.height = '0';
    ta.style.height = `${ta.scrollHeight}px`;
    // Clamped by CSS max-height: offer the rest only when something is cut off.
    btn.hidden = card.classList.contains('all') || ta.scrollHeight <= ta.clientHeight + 2;
  };
  const showAll = () => { card.classList.add('all'); btn.hidden = true; fit(); };
  btn.addEventListener('click', () => { showAll(); ta.focus(); });
  // Editing needs the whole text.
  ta.addEventListener('focus', showAll);
  ta.addEventListener('input', fit);
  // Re-measure when the width changes (wrapping; the card can lay out after the mount).
  let w = 0;
  new ResizeObserver(() => { if (card.clientWidth !== w) { w = card.clientWidth; fit(); } }).observe(card);
  box.addEventListener('toggle', fit);
  form.addEventListener('change', (e) => { if ((e.target as HTMLInputElement).name === 'quote') fit(); });
  fit();
}
