import { currentThread, applyLabel, fetchLabels, hasLabel, reply } from '../islands/actions';
import { promptJson, rewrite, summarize, supported, type Kind, type Len, type Tone } from './api';
import { threadMessages, transcript } from './text';
import { normalize, type RuleDraft } from './rule';
import { ruleRequest } from './rule';
import { decode, sentence } from '../rule-text';
import { busy } from '../progress';

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = '', text = ''): HTMLElementTagNameMap[K] => {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (text) n.textContent = text;
  return n;
};

/** Shared status line: "Downloading model… 42%" while Chrome fetches Gemini Nano. */
function status(host: HTMLElement) {
  const s = el('span', 'lai-status muted small');
  s.setAttribute('role', 'status');
  host.append(s);
  return {
    progress: (p: number | null) => { s.textContent = p === null ? '' : `Downloading on-device model… ${Math.round(p * 100)}%`; },
    busy: (t: string) => { s.textContent = t; },
    clear: () => { s.textContent = ''; },
  };
}

async function run(btn: HTMLButtonElement, st: ReturnType<typeof status>, busy: string, fn: (p: (n: number | null) => void) => Promise<void>) {
  btn.disabled = true;
  st.busy(busy);
  try { await fn((p) => (p === null ? st.busy(busy) : st.progress(p))); st.clear(); }
  catch { st.busy('On-device AI could not run (model busy or still downloading).'); }
  finally { btn.disabled = false; }
}

function button(label: string, title: string): HTMLButtonElement {
  const b = el('button', 'btn btn-ghost btn-sm', label);
  b.type = 'button';
  b.title = title;
  return b;
}

// ── Thread: TL;DR, quick replies, label suggestion ───────────────────────────────────────────
const REPLY_SYSTEM = 'You help the user answer email. Write replies in the first person as the recipient. Each reply is one to three short sentences, polite, concrete, and does not invent facts, dates or commitments.';
const LABEL_SYSTEM = 'You file emails under one label from a fixed list. Choose the single best label, or "none" if no label clearly fits.';

async function enhanceThread(art: HTMLElement): Promise<void> {
  if (art.dataset.lai) return;
  art.dataset.lai = '1';
  const [sum, prompt] = await Promise.all([supported('summarizer'), supported('prompt')]);
  if (!sum && !prompt) return;
  const tb = art.querySelector('.toolbar');
  if (!tb) return;
  const bar = el('div', 'local-ai');
  bar.setAttribute('aria-label', 'On-device AI');
  const out = el('div', 'lai-out');
  const st = status(bar);
  const text = () => transcript(threadMessages(art));
  const show = (...n: Node[]) => out.replaceChildren(...n);

  if (sum) {
    const b = button('✦ TL;DR', 'Summarize this conversation on your device');
    b.addEventListener('click', () => void run(b, st, 'Summarizing…', async (p) => {
      const t = await summarize(text(), p);
      const box = el('p', 'lai-card');
      box.append(el('strong', '', 'TL;DR '), document.createTextNode(t));
      show(box);
    }));
    bar.prepend(b);
  }
  if (prompt) {
    const r = button('✦ Quick replies', 'Draft three short replies on your device');
    r.addEventListener('click', () => void run(r, st, 'Drafting replies…', async (p) => {
      const { replies } = await promptJson<{ replies: string[] }>(
        REPLY_SYSTEM,
        `Conversation (oldest first):\n${text()}\n\nSuggest three different short replies to the last message: one accepting/agreeing, one declining or deferring, one asking a clarifying question.`,
        { type: 'object', properties: { replies: { type: 'array', items: { type: 'string', maxLength: 280 }, minItems: 3, maxItems: 3 } }, required: ['replies'] },
        p,
      );
      const card = el('div', 'lai-card lai-replies');
      replies.forEach((t) => {
        const c = el('button', 'lai-chip', t);
        c.type = 'button';
        c.addEventListener('click', () => useReply(t));
        card.append(c);
      });
      show(card);
    }));
    const l = button('✦ Suggest label', 'Pick the best existing label on your device');
    l.addEventListener('click', () => void run(l, st, 'Choosing a label…', async (p) => {
      const names = (await fetchLabels()).filter((n) => !hasLabel(n));
      if (!names.length) return show(el('p', 'lai-card muted', 'No other labels to suggest.'));
      const { label } = await promptJson<{ label: string }>(
        LABEL_SYSTEM,
        `Labels: ${names.join(', ')}\n\nEmail:\n${text()}`,
        { type: 'object', properties: { label: { type: 'string', enum: [...names, 'none'] } }, required: ['label'] },
        p,
      );
      if (label === 'none' || !names.includes(label)) return show(el('p', 'lai-card muted', 'No label clearly fits.'));
      const c = el('button', 'lai-chip', `Apply “${label}”`);
      c.type = 'button';
      c.addEventListener('click', () => { void applyLabel(label, 'add'); c.disabled = true; c.textContent = `Applied “${label}”`; });
      show(el('span', 'lai-card', 'Suggested: '), c);
    }));
    bar.append(r, l);
  }
  bar.append(out);
  // v19: the reader scrolls only .thread-body; the AI row belongs at its top (inside the gutter).
  const body = art.querySelector('.thread-body');
  if (body) body.prepend(bar); else tb.after(bar);
}

/** Open the reply form and drop the chosen text in once it is rendered. */
function useReply(text: string): void {
  if (!currentThread()) return;
  reply();
  const fill = (): boolean => {
    const ta = document.querySelector<HTMLTextAreaElement>('#compose textarea[name=body]');
    if (!ta) return false;
    ta.value = text;
    ta.dispatchEvent(new Event('input', { bubbles: true }));
    ta.focus();
    ta.setSelectionRange(text.length, text.length);
    return true;
  };
  const mo = new MutationObserver(() => { if (fill()) mo.disconnect(); });
  mo.observe(document.getElementById('pane') ?? document.body, { childList: true, subtree: true });
  setTimeout(() => mo.disconnect(), 5000);
}

// ── Compose: rewrite / shorten / tone ────────────────────────────────────────────────────────
const REWRITES: [string, Tone, Len, string][] = [
  ['Shorter', 'as-is', 'shorter', 'Make the draft shorter'],
  ['Friendlier', 'more-casual', 'as-is', 'Make the tone friendlier'],
  ['More formal', 'more-formal', 'as-is', 'Make the tone more formal'],
];

async function enhanceCompose(form: HTMLFormElement): Promise<void> {
  if (form.dataset.lai) return;
  form.dataset.lai = '1';
  if (!(await supported('rewriter'))) return;
  const ta = form.querySelector<HTMLTextAreaElement>('textarea[name=body]');
  const foot = form.querySelector('.sheet-foot');
  if (!ta || !foot) return;
  const bar = el('div', 'local-ai lai-compose');
  bar.setAttribute('aria-label', 'On-device rewrite');
  const st = status(bar);
  let prev: { value: string } | null = null;
  const undo = button('Undo rewrite', 'Restore the text before the rewrite');
  undo.hidden = true;
  undo.addEventListener('click', () => { if (prev) { ta.value = prev.value; ta.dispatchEvent(new Event('input', { bubbles: true })); } undo.hidden = true; });
  for (const [label, tone, len, title] of REWRITES) {
    const b = button(`✦ ${label}`, `${title} (on your device)`);
    b.addEventListener('click', () => {
      const [s, e] = [ta.selectionStart, ta.selectionEnd];
      const part = e > s;
      const src = part ? ta.value.slice(s, e) : ta.value;
      if (!src.trim()) return st.busy('Write something first.');
      void run(b, st, 'Rewriting…', async (p) => {
        const out = await rewrite(src, tone, len, p);
        prev = { value: ta.value };
        ta.value = part ? ta.value.slice(0, s) + out + ta.value.slice(e) : out;
        ta.dispatchEvent(new Event('input', { bubbles: true }));
        undo.hidden = false;
      });
    });
    bar.append(b);
  }
  bar.append(undo);
  foot.before(bar);
}

// ── Smart rules: describe a rule in plain words ──────────────────────────────────────────────
const summary = (d: RuleDraft): string => sentence(d.conditions.match, d.conditions.conditions.map((c) => decode(c)), d.actions);

/** "Describe a rule" box on top of the rules page. Result = proposal card; nothing is saved. */
async function enhanceRules(page: HTMLElement): Promise<void> {
  if (page.dataset.lai) return;
  page.dataset.lai = '1';
  const host = page.querySelector<HTMLElement>('.rule-editor');
  if (!host || !(await supported('prompt'))) return;
  const box = el('section', 'rule-ai');
  box.setAttribute('aria-label', 'Describe a rule');
  box.append(el('h2', 'rule-ai-title', '✦ Describe a rule'), el('p', 'muted small', 'Say it in plain words. Gemini Nano on your device proposes the rule; nothing is saved until you create it.'));
  const form = el('form', 'rule-words');
  const input = el('input', 'input');
  input.type = 'text';
  input.name = 'words';
  input.autocomplete = 'off';
  input.placeholder = 'e.g. “archive newsletters from @news.com and label them News”';
  input.setAttribute('aria-label', 'Describe a rule in plain words');
  const btn = el('button', 'btn btn-primary', 'Propose rule');
  btn.type = 'submit';
  form.append(input, btn);
  const hint = el('p', 'rule-ai-hint muted small');
  hint.setAttribute('role', 'status');
  const card = el('div', 'rule-ai-card');
  card.hidden = true;
  box.append(form, hint, card);
  let draft: RuleDraft | undefined;
  let refining = false;

  const propose = async (text: string, prev?: RuleDraft): Promise<void> => {
    hint.textContent = 'Reading your description…';
    const off = busy(btn);
    try {
      const labels = await fetchLabels();
      const q = ruleRequest(text, labels, prev);
      const raw = await promptJson<unknown>(q.system, q.prompt, q.schema, (p) => { hint.textContent = p === null ? 'Reading your description…' : `Downloading on-device model… ${Math.round(p * 100)}%`; }, { omitSchema: true });
      const d = normalize(raw, labels);
      if (!d) { hint.textContent = 'Could not turn that into a rule. Name the sender or subject and what to do.'; return; }
      hint.textContent = '';
      show(d);
    } catch { hint.textContent = 'On-device AI could not run (model busy or still downloading). Try again.'; }
    finally { off(); }
  };

  const show = (d: RuleDraft): void => {
    draft = d;
    refining = false;
    const sum = el('p', 'rule-ai-sum', summary(d));
    sum.dataset.name = d.name;
    const use = el('button', 'btn btn-primary btn-sm', 'Use rule');
    use.type = 'button';
    use.dataset.aiUse = '1';
    use.title = 'Fill the editor below; nothing is saved yet';
    const refine = el('button', 'btn btn-ghost btn-sm', 'Refine');
    refine.type = 'button';
    refine.dataset.aiRefine = '1';
    const discard = el('button', 'btn btn-ghost btn-sm', 'Discard');
    discard.type = 'button';
    discard.dataset.aiDiscard = '1';
    const row = el('div', 'rule-ai-actions');
    row.append(use, refine, discard);
    const more = el('form', 'rule-words rule-ai-refine');
    more.hidden = true;
    const ri = el('input', 'input');
    ri.type = 'text';
    ri.autocomplete = 'off';
    ri.placeholder = 'What should change? e.g. “also mark it read”';
    ri.setAttribute('aria-label', 'Refine the proposed rule');
    const go = el('button', 'btn btn-sm', 'Update');
    go.type = 'submit';
    more.append(ri, go);
    card.replaceChildren(el('div', 'rule-ai-lead muted small', 'Proposed rule'), sum, row, more);
    card.hidden = false;
    use.addEventListener('click', () => {
      host.dispatchEvent(new CustomEvent('rule-preview', { detail: d }));
      hint.textContent = 'Filled in below: check it, edit if needed, then create the rule.';
      card.hidden = true;
    });
    refine.addEventListener('click', () => { refining = !refining; more.hidden = !refining; if (refining) ri.focus(); });
    discard.addEventListener('click', () => { draft = undefined; card.hidden = true; card.replaceChildren(); hint.textContent = ''; input.focus(); });
    more.addEventListener('submit', (e) => { e.preventDefault(); const t = ri.value.trim(); if (t && draft) void propose(t, draft); });
  };

  form.addEventListener('submit', (e) => {
    e.preventDefault();
    const text = input.value.trim();
    if (text) void propose(text);
  });
  const anchor = page.querySelector('nav.tabs');
  if (anchor) anchor.after(box); else host.before(box);
}

export function enhance(root: ParentNode): void {
  const rules = document.querySelector<HTMLElement>('#pane #smart-rules');
  if (rules) void enhanceRules(rules);
  const art = root.querySelector<HTMLElement>('#pane article.thread[data-thrid]') ?? (root as Element).closest?.('article.thread');
  if (art) void enhanceThread(art as HTMLElement);
  const f = document.getElementById('compose');
  if (f instanceof HTMLFormElement) void enhanceCompose(f);
}
export type { Kind };
