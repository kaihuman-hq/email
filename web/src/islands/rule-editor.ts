// Smart rule editor: conditions on the left, actions on the right, live dry-run count below.
// The server renders the rule list; this island builds the form into `.rule-editor`.
import htmx from 'htmx.org';
import { fetchLabels, openThread } from './actions';
import { toast } from '../toast';
import { conditionsFor, initialChosen, labelMissing, nameFor, toggle, type Act, type Cond, type FromMail } from '../rule-mail-core';
import { MAX_DAYS, MIN_DAYS, PRESETS } from '../delete-after-core';
import { ADVANCED_OPS, DOMAIN_OPS, FIELDS, PLAIN_OPS, decode, encode, sentence, valueless } from '../rule-text';

interface Rule { id?: number; name: string; enabled: boolean; conditions: { match?: string; conditions: Cond[] }; actions: Act[] }

const ACTIONS: [string, string][] = [
  ['add_label', 'Add label'], ['remove_label', 'Remove label'], ['archive', 'Archive (Done)'],
  ['move', 'Move to'], ['mark_read', 'Mark read'], ['move_to_dev', 'Move to Dev'], ['flag', 'Flag: needs you'], ['unflag', 'Clear flag'],
  ['delete', 'Delete'], ['delete_after', 'Delete after'],
];
const CONTAINERS: [string, string][] = [
  ['needs-answer', 'Needs answer'], ['waiting', 'Waiting'], ['feed', 'Feed'], ['paper-trail', 'Records'], ['done', 'Done'], ['screener', 'Screener'],
];

type Props = Record<string, string | boolean | undefined>;
function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Props = {}, ...kids: (Node | string)[]): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (v === undefined || v === false) continue;
    if (k === 'class') el.className = String(v);
    else if (k === 'text') el.textContent = String(v);
    else el.setAttribute(k, v === true ? '' : String(v));
  }
  el.append(...kids);
  return el;
}
const select = (name: string, opts: [string, string][], value: string, label: string) => {
  const s = h('select', { name, 'aria-label': label });
  for (const [v, t] of opts) s.append(h('option', { value: v, selected: v === value, text: t }));
  return s;
};
const removeBtn = () => h('button', { type: 'button', class: 'btn btn-ghost btn-icon btn-sm act', 'data-remove': true, 'aria-label': 'Remove', title: 'Remove', text: '×' });

const opSelect = (field: string, value: string) => {
  const s = h('select', { name: 'op', 'aria-label': 'Comparison' });
  const add = (parent: Element, ops: [string, string][]) => ops.forEach(([v, t]) => parent.append(h('option', { value: v, selected: v === value, text: t })));
  if (field === 'from_domain') add(s, DOMAIN_OPS);
  else {
    add(s, PLAIN_OPS);
    const adv = h('optgroup', { label: 'Advanced' });
    add(adv, ADVANCED_OPS);
    s.append(adv);
  }
  return s;
};

function condRow(stored: Cond): HTMLElement {
  const c = decode(stored);
  const row = h('div', { class: 'rule-row cond-row' });
  const field = select('field', FIELDS, c.field, 'Field');
  const header = h('input', { class: 'input', name: 'header', type: 'text', placeholder: 'X-Header-Name', 'aria-label': 'Header name', value: c.header ?? '' });
  const value = h('input', { class: 'input', name: 'value', type: 'text', placeholder: 'text to match', 'aria-label': 'Value', value: c.value });
  let op = opSelect(c.field, (c.negate ? '!' : '') + (c.op ?? 'contains'));
  const sync = () => {
    header.hidden = field.value !== 'header';
    value.hidden = valueless(op.value);
    value.placeholder = field.value === 'from_domain' ? 'shop.example' : 'text to match';
  };
  field.addEventListener('change', () => {
    const next = opSelect(field.value, op.value);
    if (next.value !== op.value) next.selectedIndex = 0;
    op.replaceWith(next);
    op = next;
    op.addEventListener('change', sync);
    sync();
  });
  op.addEventListener('change', sync);
  row.append(field, header, op, value, removeBtn());
  sync();
  return row;
}

function actRow(a: Act): HTMLElement {
  const row = h('div', { class: 'rule-row act-row' });
  const kind = a.type === 'set_needs_action' ? (a.value === false ? 'unflag' : 'flag') : a.type;
  const type = select('type', ACTIONS, kind, 'Action');
  const label = h('input', { class: 'input', name: 'label', type: 'text', placeholder: 'Choose or type a label', list: 'rule-labels', 'aria-label': 'Label', value: a.label ?? '' });
  const cont = select('container', CONTAINERS, a.container ?? 'feed', 'Container');
  const preset = a.days && PRESETS.some((p) => p.days === a.days) ? String(a.days) : a.days ? 'custom' : '30';
  const after = select('days', [...PRESETS.map((p): [string, string] => [String(p.days), p.label]), ['custom', 'Custom…']], preset, 'Delete after');
  const custom = h('input', { class: 'input', name: 'custom', type: 'number', min: String(MIN_DAYS), max: String(MAX_DAYS), placeholder: 'days', 'aria-label': 'Days', value: preset === 'custom' ? String(a.days) : '' });
  const sync = () => {
    label.hidden = !/label/.test(type.value);
    cont.hidden = type.value !== 'move';
    after.hidden = type.value !== 'delete_after';
    custom.hidden = after.hidden || after.value !== 'custom';
  };
  type.addEventListener('change', sync);
  after.addEventListener('change', sync);
  sync();
  row.append(type, label, cont, after, custom, removeBtn());
  return row;
}

/** Days of a "Delete after" row: the preset, or the custom number (NaN when empty / out of range). */
function daysOf(row: Element): number {
  const v = val(row, 'days') === 'custom' ? Number(val(row, 'custom')) : Number(val(row, 'days'));
  return Number.isInteger(v) && v >= MIN_DAYS && v <= MAX_DAYS ? v : NaN;
}

const val = (row: Element, name: string) => (row.querySelector<HTMLInputElement | HTMLSelectElement>(`[name=${name}]`)?.value ?? '').trim();

function rawActs(form: HTMLFormElement): Act[] {
  return [...form.querySelectorAll('.act-row')].map((r): Act => ({ type: val(r, 'type'), label: val(r, 'label') }));
}

function read(form: HTMLFormElement): Rule {
  const conds = [...form.querySelectorAll('.cond-row')].map((r): Cond => {
    const op = val(r, 'op');
    const c: Cond = { field: val(r, 'field'), op: op.replace('!', ''), value: valueless(op) ? '' : val(r, 'value') };
    if (c.field === 'header') c.header = val(r, 'header');
    if (op.startsWith('!')) c.negate = true;
    return encode(c);
  }).filter((c) => c.value || valueless(c.op ?? ''));
  const acts = [...form.querySelectorAll('.act-row')].map((r): Act => {
    const t = val(r, 'type');
    if (t === 'flag' || t === 'unflag') return { type: 'set_needs_action', value: t === 'flag' };
    if (t === 'move') return { type: t, container: val(r, 'container') };
    if (/label/.test(t)) return { type: t, label: val(r, 'label') };
    if (t === 'delete_after') return { type: t, days: daysOf(r) };
    return { type: t };
  }).filter((a) => !/label/.test(a.type) || a.label);
  return {
    name: val(form, 'name'),
    enabled: true,
    conditions: { match: val(form, 'match') || 'all', conditions: conds },
    actions: acts,
  };
}

const body = (o: Record<string, string>) => new URLSearchParams(o);
const plain = (html: string) => (new DOMParser().parseFromString(html, 'text/html').body.textContent ?? '').trim();

export function ruleEditor(host: HTMLElement): void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;

  const close = () => { host.hidden = true; host.replaceChildren(); };

  function open(rule: Rule, mail?: FromMail): void {
    const conds = h('div', { class: 'rule-rows' });
    const acts = h('div', { class: 'rule-rows' });
    let chosen = mail ? initialChosen(mail.candidates) : new Set<string>();
    if (mail) rule = { ...rule, conditions: { match: 'all', conditions: conditionsFor(mail.candidates, chosen) }, actions: mail.actions?.length ? mail.actions : rule.actions };
    (rule.conditions.conditions.length ? rule.conditions.conditions : [{ field: 'from', value: '' }]).forEach((c) => conds.append(condRow(c)));
    (rule.actions.length ? rule.actions : [{ type: 'add_label' }]).forEach((a) => acts.append(actRow(a)));
    const said = h('p', { class: 'rule-sentence', 'aria-live': 'polite' });
    const count = h('p', { class: 'rule-count muted', 'aria-live': 'polite', text: 'Add a condition to see what it matches.' });
    const sample = h('ol', { class: 'rule-sample' });
    const error = h('p', { class: 'error', role: 'alert' });
    error.hidden = true;
    const form = h('form', { class: 'rule-form', novalidate: true },
      h('label', { class: 'rule-name' }, h('span', { text: 'Name' }),
        h('input', { name: 'name', type: 'text', placeholder: 'e.g. Newsletters to Feed', required: true, value: rule.name })),
      h('div', { class: 'rule-cols' },
        h('fieldset', {}, h('legend', {}, 'If ', select('match', [['all', 'all'], ['any', 'any']], rule.conditions.match ?? 'all', 'Match mode'), ' of these match'),
          conds, h('button', { type: 'button', class: 'btn btn-sm btn-ghost', 'data-add': 'cond', text: '+ Condition' })),
        h('fieldset', {}, h('legend', { text: 'Then' }),
          acts, h('button', { type: 'button', class: 'btn btn-sm btn-ghost', 'data-add': 'act', text: '+ Action' }))),
      h('div', { class: 'rule-dry' }, said, count, sample),
      ...(mail ? [h('label', { class: 'rule-apply-now' }, h('input', { type: 'checkbox', name: 'apply-now', checked: true }), h('span', { text: 'Also apply to matching mail already here' }))] : []),
      error,
      h('footer', { class: 'rule-foot' },
        h('button', { type: 'submit', class: 'btn btn-primary', text: rule.id ? 'Save changes' : 'Create rule' }),
        h('button', { type: 'button', class: 'btn btn-ghost', 'data-cancel': true, text: 'Cancel' }),
        h('span', { class: 'muted small', text: 'New mail only. Use “Apply to existing mail” on a saved rule for the rest. ' }, h('a', { href: '#rules-runs', 'hx-get': '/rules/runs', 'hx-target': '#pane', text: 'See what rules did' }))),
      h('datalist', { id: 'rule-labels' }));
    void fetchLabels().then((names) => form.querySelector('datalist')?.append(...names.map((n) => h('option', { value: n }))));

    const dry = async () => {
      const r = read(form);
      const mine = ++seq;
      if (!r.conditions.conditions.length) {
        count.textContent = 'Add a condition to see what it matches.';
        sample.replaceChildren();
        return;
      }
      try {
        const res = await fetch('/smart-rules/dry-run', {
          method: 'POST', headers: { Accept: 'application/json' }, body: body({ conditions: JSON.stringify(r.conditions) }),
        });
        if (mine !== seq) return;
        if (!res.ok) { count.textContent = plain(await res.text()) || 'This rule is not valid yet.'; sample.replaceChildren(); return; }
        const d = (await res.json()) as { matched: number; sample: { subject: string; snippet: string }[] };
        const now = form.querySelector('.rule-apply-now span');
        if (now) now.textContent = `Also apply to the ${d.matched} matching conversation${d.matched === 1 ? '' : 's'} already here`;
        count.replaceChildren(h('strong', { text: String(d.matched) }), d.matched === 1 ? ' stored conversation matches.' : ' stored conversations match.');
        sample.replaceChildren(...d.sample.slice(0, 5).map((t) =>
          h('li', {}, h('span', { class: 'subject', text: t.subject || '(no subject)' }), h('span', { class: 'snippet', text: t.snippet }))));
      } catch { if (mine === seq) count.textContent = 'Could not run the dry run.'; }
    };
    const say = () => { const r = read(form); said.textContent = sentence(r.conditions.match ?? 'all', r.conditions.conditions, r.actions); };
    const schedule = () => {
      say();
      clearTimeout(timer);
      // Never show a count of the previous conditions while the new one runs.
      seq++;
      count.textContent = 'Counting…';
      sample.replaceChildren();
      timer = setTimeout(() => void dry(), 350);
    };
    const submit = () => form.querySelector<HTMLButtonElement>('button[type=submit]')!;
    const gate = () => { submit().disabled = labelMissing(rawActs(form)); };

    form.addEventListener('input', schedule);
    form.addEventListener('change', schedule);
    form.addEventListener('input', gate);
    form.addEventListener('change', gate);
    form.addEventListener('click', (e) => {
      const el = e.target as Element;
      const add = el.closest<HTMLElement>('[data-add]')?.dataset.add;
      if (add === 'cond') conds.append(condRow({ field: 'from', value: '' }));
      if (add === 'act') acts.append(actRow({ type: 'add_label' }));
      const rm = el.closest('[data-remove]');
      if (rm) { rm.closest('.rule-row')?.remove(); schedule(); gate(); }
      if (add === 'act') gate();
      if (el.closest('[data-cancel]')) close();
    });
    form.addEventListener('submit', (e) => {
      e.preventDefault();
      const r = read(form);
      const fail = (m: string) => { error.textContent = m; error.hidden = false; };
      if (!r.name) return fail('Give the rule a name.');
      if ([...form.querySelectorAll('.cond-row')].some((row) => !val(row, 'value') && !valueless(val(row, 'op')))) return fail('Fill in or remove the empty condition.');
      if (!r.conditions.conditions.length) return fail('Add at least one condition with a value.');
      if (labelMissing(rawActs(form))) return fail('Choose or type a label.');
      if (r.actions.some((a) => a.type === 'delete_after' && !a.days)) return fail(`Delete after: enter ${MIN_DAYS} to ${MAX_DAYS} days.`);
      if (!r.actions.length) return fail('Add at least one action.');
      const applyNow = form.querySelector<HTMLInputElement>('[name=apply-now]')?.checked === true;
      void fetch(rule.id ? `/smart-rules/${rule.id}` : '/smart-rules', {
        method: 'POST', headers: { Accept: 'application/json' },
        body: body({ name: r.name, enabled: String(rule.enabled), conditions: JSON.stringify(r.conditions), actions: JSON.stringify(r.actions) }),
      }).then(async (res) => {
        if (!res.ok) return fail(plain(await res.text()) || 'Could not save the rule.');
        if (applyNow) {
          const { id } = (await res.json()) as { id: number };
          const ap = await fetch(`/smart-rules/${id}/apply`, { method: 'POST', headers: { Accept: 'application/json' }, body: body({ dry_run: '0' }) });
          if (ap.ok) {
            const d = (await ap.json()) as { matched: number; changed: number };
            toast(`Rule created · applied to ${d.changed} conversation${d.changed === 1 ? '' : 's'}`);
            htmx.trigger(document.body, 'mail-changed');
          } else toast('Rule created, but applying it failed');
        } else if (mail) toast('Rule created');
        // From an email: back to that email; else the rule list.
        if (mail) openThread(String(mail.thread), false);
        else void htmx.ajax('get', '/smart-rules', '#pane');
      }, () => fail('Could not save the rule.'));
    });

    const nameIn = form.querySelector<HTMLInputElement>('[name=name]')!;
    if (mail) {
      let named = false;
      const autoName = () => { if (!named) nameIn.value = nameFor(mail.candidates, chosen, read(form).actions); };
      nameIn.addEventListener('input', () => { named = true; });
      const boxes = mail.candidates.map((cand) =>
        h('label', { class: 'rule-pick' }, h('input', { type: 'checkbox', name: 'pick', value: cand.id, checked: chosen.has(cand.id) }), h('span', { text: cand.label })));
      const pick = h('fieldset', { class: 'rule-from-mail' }, h('legend', { text: mail.sender ? `From this email · ${mail.sender}` : 'From this email' }), ...boxes);
      pick.addEventListener('change', (e) => {
        e.stopPropagation();
        const box = e.target as HTMLInputElement;
        chosen = toggle(chosen, box.value, mail.candidates);
        pick.querySelectorAll<HTMLInputElement>('[name=pick]').forEach((b) => { b.checked = chosen.has(b.value); });
        conds.replaceChildren(...conditionsFor(mail.candidates, chosen).map(condRow));
        autoName();
        schedule();
      });
      form.addEventListener('input', (e) => { if (e.target !== nameIn) autoName(); });
      form.addEventListener('change', (e) => { if (e.target !== nameIn) autoName(); });
      form.prepend(pick);
      autoName();
    }
    host.replaceChildren(form);
    htmx.process(form);
    say();
    host.hidden = false;
    gate();
    if (mail) form.querySelector<HTMLInputElement>('.act-row [name=label]')?.focus();
    else nameIn.focus();
    host.scrollIntoView({ block: 'nearest' });
    if (rule.id || rule.conditions.conditions.length) void dry();
  }

  // "Create rule from this email" (`GET /smart-rules?thread=`): the server embeds the candidates.
  if (host.dataset.fromMail) {
    try { open({ name: '', enabled: true, conditions: { match: 'all', conditions: [] }, actions: [] }, JSON.parse(host.dataset.fromMail) as FromMail); } catch { /* malformed: plain page */ }
  }

  // Preview from the on-device "describe a rule" form: fills the form, saves nothing.
  host.addEventListener('rule-preview', (e) => open((e as CustomEvent<Rule>).detail));

  const page = host.closest('section') ?? document;
  page.addEventListener('click', (e) => {
    const el = e.target as Element;
    if (el.closest('[data-rule-new]')) open({ name: '', enabled: true, conditions: { match: 'all', conditions: [] }, actions: [] });
    const edit = el.closest('[data-rule-edit]')?.closest<HTMLElement>('[data-rule]');
    if (edit) {
      try { open(JSON.parse(edit.dataset.rule ?? '') as Rule); } catch { /* malformed data-rule: ignore */ }
    }
  });
}
