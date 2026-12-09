// Small modal choices for calendar writes (bulk confirm pattern): recurrence scope and notify guests.
import type { Scope } from './edit-core.ts';
import { KEYMAP, remap, effectiveKey } from '../keymap';
import { translateKey } from '../keymap-core';

/** The key shown for a choice: its remap (rows `cal-dialog:<key>`), else the default. */
const shownKey = (key: string): string => (KEYMAP.some((r) => r.id === `cal-dialog:${key}`) ? effectiveKey(`cal-dialog:${key}`) : key);

export interface Choice<T> { value: T; label: string; key: string; hint?: string }

/** Modal with one button per choice; resolves null on Esc / cancel. Keys pick a choice, Enter the focused one. */
export function choose<T>(title: string, text: string, choices: Choice<T>[], preset = 0, kind = ''): Promise<T | null> {
  return new Promise((resolve) => {
    const dlg = document.createElement('dialog');
    dlg.className = `cal-choice ${kind}`.trim();
    const form = document.createElement('form');
    form.method = 'dialog';
    form.className = 'sheet';
    const h = document.createElement('h3');
    h.textContent = title;
    form.append(h);
    if (text) {
      const p = document.createElement('p');
      p.className = 'muted';
      p.textContent = text;
      form.append(p);
    }
    const list = document.createElement('div');
    list.className = 'cal-choices';
    let done = false;
    const finish = (v: T | null): void => {
      if (done) return;
      done = true;
      dlg.close();
      dlg.remove();
      resolve(v);
    };
    choices.forEach((c, i) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = `cal-btn${i === preset ? ' primary' : ''}`;
      b.dataset.choice = String(i);
      const l = document.createElement('span');
      l.textContent = c.label;
      b.append(l);
      if (c.hint) {
        const s = document.createElement('small');
        s.textContent = c.hint;
        b.append(s);
      }
      const k = document.createElement('kbd');
      k.textContent = shownKey(c.key);
      b.append(k);
      b.addEventListener('click', () => finish(c.value));
      list.append(b);
    });
    const cancel = document.createElement('button');
    cancel.type = 'button';
    cancel.className = 'cal-btn ghost';
    cancel.textContent = 'Cancel';
    cancel.addEventListener('click', () => finish(null));
    form.append(list, cancel);
    dlg.append(form);
    dlg.addEventListener('cancel', (e) => { e.preventDefault(); finish(null); });
    dlg.addEventListener('keydown', (e) => {
      // Remap (namespace `cal-dialog`): a target acts as the original key, a freed original does nothing.
      const k = e.key.length === 1 ? translateKey(e.key, remap(), KEYMAP, 'cal-dialog') : e.key;
      const i = choices.findIndex((c) => c.key === k);
      if (i >= 0 && !e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        e.stopPropagation();
        finish(choices[i]!.value);
      }
    });
    document.body.append(dlg);
    dlg.showModal();
    list.querySelector<HTMLButtonElement>(`[data-choice="${preset}"]`)?.focus();
  });
}

const SCOPES: Record<Scope, Choice<Scope>> = {
  this: { value: 'this', label: 'This event', key: '1' },
  following: { value: 'following', label: 'This and following events', key: '2' },
  all: { value: 'all', label: 'All events', key: '3' },
};

/** "Edit / Delete recurring event": the offered scopes, first preselected. */
export function askScope(verb: 'Change' | 'Delete' | 'Answer', options: Scope[]): Promise<Scope | null> {
  return choose(`${verb} recurring event`, '', options.map((s) => SCOPES[s]), 0, 'scope');
}

/** Send invitations / updates to guests? true = send. */
export function askNotify(guests: number, verb: 'invite' | 'update' | 'cancel'): Promise<boolean | null> {
  const n = `${guests} guest${guests === 1 ? '' : 's'}`;
  const title = verb === 'invite' ? `Send invitations to ${n}?` : verb === 'cancel' ? `Tell ${n} it is cancelled?` : `Send updates to ${n}?`;
  return choose(title, 'Google Calendar sends the email.', [
    { value: true, label: 'Send', key: 's' },
    { value: false, label: "Don't send", key: 'd' },
  ], 0, 'notify');
}
