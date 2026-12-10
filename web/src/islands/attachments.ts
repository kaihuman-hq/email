// Compose attachments (v17 WP-2): Attach button / Ctrl/⌘ Shift A, drag and drop on the form,
// pasted files. Files go to `POST /uploads` first; the form then sends their ids in `atts`.
// Forwarding lists the original's attachments as removable chips (`fwd_drop`).
// Markup: `attach_block` in server/src/web/templates.rs.
import { begin, busy, task, type Task } from '../progress';
import { type Att, dropValue, fmtSize, iconKind, idsValue, limitMessage, over, total, uploadUrl } from '../attach-core';

interface Item { att?: Att; li: HTMLLIElement; xhr?: XMLHttpRequest; size: number }

export function attachments(root: HTMLElement): void {
  const form = root.closest('form');
  if (!form) return;
  const q = <T extends HTMLElement>(s: string) => root.querySelector<T>(s);
  const ids = q<HTMLInputElement>('input[name=atts]');
  const drop = q<HTMLInputElement>('input[name=fwd_drop]');
  const pick = q<HTMLButtonElement>('[data-attach-pick]');
  const input = q<HTMLInputElement>('[data-attach-input]');
  const msg = q<HTMLElement>('[data-attach-msg]');
  const list = q<HTMLUListElement>('[data-att-list]');
  const fwd = q<HTMLUListElement>('[data-att-fwd]');
  const icons = q<HTMLTemplateElement>('[data-att-icons]');
  const from = form.querySelector<HTMLSelectElement>('select[name=from]');
  if (!ids || !drop || !pick || !input || !msg || !list) return;

  const items: Item[] = [];
  // Send pressed while files upload: the send waits ("Waiting for uploads (2 of 3)…") and goes out
  // by itself when the last one is in; a failed upload stops it.
  let wait: { t: Task; release: () => void } | undefined;
  const pending = () => items.filter((i) => i.xhr).length;
  const resume = (err?: string) => {
    if (!wait) return;
    const w = wait;
    if (err) { wait = undefined; w.release(); w.t.fail(err, () => form.requestSubmit()); return; }
    const left = pending();
    if (left) { w.t.step('Waiting for uploads', items.length - left, items.length); return; }
    wait = undefined;
    w.release();
    w.t.done();
    form.dataset.skipCheck = '1'; // the send checks ran on the first Send (islands/send-check.ts)
    form.requestSubmit();
  };
  const dropped = new Set<number>();

  const limit = () => Number(from?.selectedOptions[0]?.dataset.attLimit ?? 0);
  const provider = () => from?.selectedOptions[0]?.dataset.attProvider ?? '';
  const forwarding = () => form.querySelector<HTMLInputElement>('input[name=mode]:checked')?.value === 'forward';
  const fwdBytes = () => {
    if (!fwd || !forwarding()) return 0;
    let n = 0;
    fwd.querySelectorAll<HTMLElement>('[data-fwd]').forEach((li) => {
      if (!dropped.has(Number(li.dataset.fwd))) n += Number(li.dataset.size ?? 0);
    });
    return n;
  };
  const uploaded = () => items.filter((i): i is Item & { att: Att } => !!i.att).map((i) => i.att);
  const bytes = (extra = 0) => total(uploaded(), fwdBytes() + extra);
  const say = (text: string, bad = false) => {
    msg.textContent = text;
    msg.classList.toggle('bad', bad && !!text);
  };
  const sync = () => {
    ids.value = idsValue(uploaded());
    // Read by islands/drafts.ts: the files are part of the draft (fix WP-2).
    ids.dataset.meta = JSON.stringify(uploaded());
    drop.value = forwarding() ? dropValue(dropped) : '';
    if (fwd) fwd.hidden = !forwarding() || fwd.querySelectorAll('[data-fwd]').length === 0;
    const b = bytes();
    if (over(b, limit())) say(limitMessage(b, limit(), provider()), true);
    else if (msg.classList.contains('bad')) say('');
  };

  const icon = (kind: string): Node | null => icons?.content.querySelector(`[data-kind=${kind}] svg`)?.cloneNode(true) ?? null;
  const row = (name: string): HTMLLIElement => {
    const li = document.createElement('li');
    li.className = 'att-item';
    const ic = icon(iconKind(name, ''));
    if (ic) li.append(ic);
    li.append(Object.assign(document.createElement('span'), { className: 'att-name', textContent: name }));
    return li;
  };
  const removeBtn = (name: string, fn: () => void): HTMLButtonElement => {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'att-x';
    b.title = 'Remove';
    b.setAttribute('aria-label', `Remove ${name}`);
    const x = icon('x');
    if (x) b.append(x);
    b.addEventListener('click', fn);
    return b;
  };

  const add = (files: File[]) => {
    for (const file of files) {
      if (file.size === 0) { say(`${file.name} is empty.`, true); continue; }
      if (over(bytes(file.size), limit())) {
        say(limitMessage(bytes(file.size), limit(), provider()), true);
        continue;
      }
      say('');
      const li = row(file.name);
      const state = Object.assign(document.createElement('span'), { className: 'att-size', textContent: 'uploading…' });
      li.append(state);
      li.classList.add('busy');
      const item: Item = { li, size: file.size };
      item.xhr = send(file, item, state);
      items.push(item);
      li.append(removeBtn(file.name, () => cancel(item)));
      list.append(li);
    }
    sync();
  };

  const send = (file: File, item: Item, state: HTMLElement): XMLHttpRequest => {
    const xhr = new XMLHttpRequest();
    xhr.open('POST', uploadUrl(file.name));
    xhr.setRequestHeader('Content-Type', file.type || 'application/octet-stream');
    xhr.addEventListener('loadend', begin(), { once: true });
    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable) state.textContent = `uploading ${Math.round((e.loaded / e.total) * 100)}%`;
    };
    xhr.onload = () => {
      item.xhr = undefined;
      item.li.classList.remove('busy');
      if (xhr.status === 200) {
        item.att = JSON.parse(xhr.responseText) as Att;
        item.li.dataset.id = item.att.id;
        state.textContent = fmtSize(item.att.size);
        changed();
        resume();
      } else {
        fail(item, xhr.status === 413 ? `${file.name} is too large (limit 40 MB).` : `${file.name} could not be uploaded.`);
      }
      sync();
    };
    xhr.onerror = () => fail(item, `${file.name} could not be uploaded.`);
    xhr.send(file);
    return xhr;
  };
  const fail = (item: Item, text: string) => {
    item.li.remove();
    items.splice(items.indexOf(item), 1);
    say(text, true);
    sync();
    resume(text);
  };
  const cancel = (item: Item) => {
    item.xhr?.abort();
    if (item.att) void fetch(`/uploads/${encodeURIComponent(item.att.id)}`, { method: 'DELETE' });
    item.li.remove();
    items.splice(items.indexOf(item), 1);
    say('');
    sync();
    changed();
    resume();
  };
  /** Tell the draft autosave (a hidden field fires no input event). */
  const changed = () => { sync(); ids.dispatchEvent(new Event('change', { bubbles: true })); };

  /** A restored draft (islands/drafts.ts) brings its files back as uploaded chips. */
  const restore = (want: Att[]) => {
    for (const i of items.splice(0)) { i.xhr?.abort(); i.li.remove(); }
    for (const att of want) {
      const li = row(att.name);
      li.dataset.id = att.id;
      li.append(Object.assign(document.createElement('span'), { className: 'att-size', textContent: fmtSize(att.size) }));
      const item: Item = { li, size: att.size, att };
      items.push(item);
      li.append(removeBtn(att.name, () => cancel(item)));
      list.append(li);
    }
    sync();
  };
  form.addEventListener('draft-atts', (e) => restore((e as CustomEvent<Att[]>).detail ?? []));
  // The draft may have been filled before this island mounted.
  try { if (form.dataset.draftAtts) restore(JSON.parse(form.dataset.draftAtts) as Att[]); } catch { /* bad JSON */ }

  // "Edit and resend" (fix WP-2): files of the failed mail can be removed (`resend_drop`).
  const resend = form.querySelector<HTMLElement>('[data-resend]');
  const rdrop = resend?.querySelector<HTMLInputElement>('input[name=resend_drop]');
  resend?.querySelectorAll<HTMLElement>('[data-resend-file]').forEach((li) => {
    li.querySelector('[data-resend-remove]')?.addEventListener('click', () => {
      if (!rdrop) return;
      li.hidden = true;
      rdrop.value = [...new Set([...rdrop.value.split(',').filter(Boolean), li.dataset.resendFile ?? ''])].join(',');
    });
  });

  pick.addEventListener('click', () => input.click());
  input.addEventListener('change', () => {
    add([...(input.files ?? [])]);
    input.value = '';
  });
  form.addEventListener('keydown', (e) => {
    if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === 'a') {
      e.preventDefault();
      input.click();
    }
  });

  // Drag and drop anywhere on the form.
  let depth = 0;
  const hasFiles = (e: DragEvent) => !!e.dataTransfer && [...e.dataTransfer.types].includes('Files');
  form.addEventListener('dragenter', (e) => {
    if (!hasFiles(e)) return;
    e.preventDefault();
    depth++;
    form.classList.add('att-drop');
  });
  form.addEventListener('dragover', (e) => { if (hasFiles(e)) e.preventDefault(); });
  form.addEventListener('dragleave', () => {
    depth = Math.max(0, depth - 1);
    if (!depth) form.classList.remove('att-drop');
  });
  form.addEventListener('drop', (e) => {
    if (!hasFiles(e)) return;
    e.preventDefault();
    depth = 0;
    form.classList.remove('att-drop');
    add([...(e.dataTransfer?.files ?? [])]);
  });

  // Pasted files (screenshots); plain text pastes are untouched.
  form.addEventListener('paste', (e) => {
    const files = [...(e.clipboardData?.files ?? [])];
    if (!files.length) return;
    e.preventDefault();
    add(files);
  });

  // Forwarded original: chips, removable.
  fwd?.querySelectorAll<HTMLElement>('[data-fwd]').forEach((li) => {
    li.querySelector('[data-att-drop]')?.addEventListener('click', () => {
      dropped.add(Number(li.dataset.fwd));
      li.hidden = true;
      sync();
    });
  });
  form.addEventListener('change', (e) => {
    const t = e.target as HTMLInputElement;
    if (t.name === 'mode' || t.name === 'from') sync();
  });

  // Hold the send while a file is still uploading or the total is over the limit.
  form.addEventListener('htmx:beforeRequest', (e) => {
    if (e.target !== form) return;
    if (pending()) {
      e.preventDefault();
      say('');
      if (!wait) {
        const btn = form.querySelector<HTMLElement>('[type=submit]');
        wait = { t: task('Sending'), release: btn ? busy(btn, 'Sending…') : () => undefined };
      }
      wait.t.step('Waiting for uploads', items.length - pending(), items.length);
    } else if (over(bytes(), limit())) {
      e.preventDefault();
      say(limitMessage(bytes(), limit(), provider()), true);
    }
  });
  form.addEventListener('htmx:afterRequest', (e) => {
    if (e.target !== form || !(e as CustomEvent<{ successful?: boolean }>).detail?.successful) return;
    items.splice(0).forEach((i) => i.li.remove());
    dropped.clear();
    fwd?.querySelectorAll<HTMLElement>('[data-fwd]').forEach((li) => { li.hidden = false; });
    sync();
  });
  sync();
}
