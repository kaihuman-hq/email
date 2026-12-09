// fix3: reaction of an open composer to a Gmail draft event (imported / dropped). Loaded on demand
// by drafts.ts so the main bundle stays small.
import { type Draft, type ServerDraft, fromServer } from '../draft-core';
import { type DraftEvent, react } from '../drafts-list-core';

export interface Ctx {
  form: HTMLFormElement;
  ev: DraftEvent;
  url: string;
  unsaved: () => boolean;
  cancel: () => void;
  fill: (d: Draft) => void;
  snap: () => Draft;
  read: () => Draft | null;
  write: (d: Draft | null) => void;
  push: () => void;
  /** Sets the server revision; `synced` = this text is the server's. */
  state: (rev: number | undefined, synced?: boolean) => void;
  /** The server copy is gone. */
  gone: () => void;
}

export function remote(c: Ctx): void {
  const { form } = c;
  const how = react(c.ev.kind, c.unsaved());
  form.querySelector('.draft-note')?.remove();
  if (how === 'ask-dropped') {
    c.cancel();
    bar(form, 'Sent or deleted in Gmail · ', [
      ['Discard', 'discardGmail', () => {
        c.write(null); c.gone();
        form.reset();
        form.querySelector('input[name=mode]:checked')?.dispatchEvent(new Event('change', { bubbles: true }));
        form.querySelector('select[name=from]')?.dispatchEvent(new Event('change', { bubbles: true }));
      }],
      ['Keep', 'keepGmail', () => { c.gone(); c.write({ ...c.snap(), at: Date.now() }); c.push(); }],
    ]);
    return;
  }
  void fetch(c.url, { headers: { accept: 'application/json' } }).then(async (r) => {
    if (!form.isConnected || r.status !== 200) return;
    const srv = fromServer(await r.json() as ServerDraft);
    const useTheirs = () => { c.cancel(); c.state(srv.rev, true); c.fill(srv); c.write(srv); };
    if (how === 'apply') { useTheirs(); bar(form, 'Updated from Gmail', []); return; }
    c.cancel();
    bar(form, 'Updated from Gmail · ', [
      ["Use Gmail's", 'useGmail', useTheirs],
      ['Keep mine', 'keepMine', () => { c.state(srv.rev); c.write({ ...c.snap(), at: Date.now() }); c.push(); }],
    ]);
  }).catch(() => { /* offline: the next open reconciles */ });
}

/** Note above the footer with buttons (`data-draft-gmail`); no buttons = a plain note. */
function bar(form: HTMLFormElement, text: string, btns: [string, string, () => void][]): void {
  const foot = form.querySelector('.sheet-foot');
  if (!foot) return;
  const p = document.createElement('p');
  p.className = 'draft-note muted small';
  p.setAttribute('role', 'status');
  p.dataset.draftGmail = '';
  p.textContent = text;
  btns.forEach(([label, data, fn], i) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'btn btn-ghost btn-sm';
    b.dataset[data] = '';
    b.textContent = label;
    b.addEventListener('click', () => { fn(); p.remove(); });
    p.append(i ? ' ' : '', b);
  });
  foot.before(p);
}
