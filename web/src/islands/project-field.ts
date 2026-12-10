// Compose "Project" select (`select#compose-project[name=project][data-island=project-field]`):
// options "" + the projects the server rendered, plus "New project…" when `data-create` is set.
// A new name becomes an option, is selected, and `input[name=create_project]` is set to 1 so
// `POST /send` creates it with the mail. Unknown value on send = 400 on the server.
import { NEW_VALUE } from '../project-core';
import { nameDialog } from '../projects';

export function projectField(sel: HTMLElement): void {
  if (!(sel instanceof HTMLSelectElement)) return;
  const form = sel.closest('form');
  const flag = form?.querySelector<HTMLInputElement>('input[name=create_project]') ?? null;
  let last = sel.value;
  let made = '';
  if (sel.hasAttribute('data-create') && ![...sel.options].some((o) => o.value === NEW_VALUE)) {
    sel.append(new Option('New project…', NEW_VALUE));
  }
  const sync = () => { if (flag) flag.value = made && sel.value === made ? '1' : ''; };
  sel.addEventListener('change', () => {
    if (sel.value !== NEW_VALUE) { last = sel.value; sync(); return; }
    sel.value = last;
    const existing = [...sel.options].map((o) => o.value).filter((v) => v && v !== NEW_VALUE && v !== made);
    nameDialog('New project', 'Use', '', existing, async (name) => {
      if (made) sel.querySelector(`option[value="${CSS.escape(made)}"]`)?.remove();
      made = name;
      const o = new Option(`${name} (new)`, name);
      sel.insertBefore(o, sel.querySelector(`option[value="${NEW_VALUE}"]`));
      sel.value = name;
      last = name;
      sync();
      sel.dispatchEvent(new Event('input', { bubbles: true })); // drafts autosave listens
      return '';
    });
  });
  // A draft restore sets `value`; keep the create flag honest.
  sel.addEventListener('input', sync);
}
