// Export conversations into a folder of a GitHub repository (docs/kaihuman-integration.md).
// The server holds the token and makes the commits; this dialog only picks the target.
import { toast } from './toast';

type Status = { connected: boolean; login?: string; source?: 'kaihuman' | 'env'; can_sign_in: boolean; repo: string; branch: string; path: string; max_files: number };
type Repo = { full_name: string; default_branch: string };
type Result = { error?: string; repo?: string; branch?: string; files?: { path: string; url: string; updated: boolean }[] };
type Last = { repo?: string; branch?: string; path?: string; format?: string };

const LAST = 'gh-export';
const PENDING = 'gh-export-pending';

function last(): Last {
  try { return JSON.parse(localStorage.getItem(LAST) ?? '{}') as Last; } catch { return {}; }
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...kids: (Node | string)[]): HTMLElementTagNameMap[K] {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids);
  return e;
}

async function api<T>(url: string, init?: RequestInit): Promise<T> {
  const r = await fetch(url, { ...init, headers: { Accept: 'application/json', 'HX-Request': 'true', ...init?.headers } });
  if (r.status === 401) throw new Error('Session expired; reload and log in');
  const body = (await r.json().catch(() => ({}))) as T & { error?: string };
  if (!r.ok && !(body as Result).files) throw new Error(body.error ?? `Request failed (${r.status})`);
  return body;
}

const today = () => {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
};

function row(label: string, control: HTMLElement): HTMLLabelElement {
  return el('label', { className: 'row' }, el('span', {}, label), control);
}

function fill(list: HTMLDataListElement, values: string[]): void {
  list.replaceChildren(...values.map((value) => el('option', { value })));
}

/** Open the export dialog for these thread ids. */
export async function exportToGithub(ids: (string | number)[]): Promise<void> {
  const list = [...new Set(ids.map(String).filter((s) => /^\d+$/.test(s)))];
  if (!list.length) return void toast('Nothing to export');
  document.querySelector('dialog.gh-export')?.remove();
  const dlg = el('dialog', { className: 'gh-export' });
  dlg.setAttribute('aria-label', 'Export to GitHub');
  const count = list.length === 1 ? '1 conversation' : `${list.length} conversations`;
  const body = el('div', { className: 'gh-body' }, el('p', { className: 'gh-note' }, 'Checking GitHub…'));
  const close = el('button', { type: 'button', className: 'btn btn-ghost', textContent: 'Cancel' });
  close.addEventListener('click', () => dlg.close());
  const foot = el('div', { className: 'sheet-foot' }, el('span', { className: 'gh-who' }), close);
  dlg.append(el('form', { className: 'sheet', method: 'dialog' }, el('header', { className: 'gh-head' }, el('strong', {}, 'Export to GitHub'), el('span', {}, count)), body, foot));
  dlg.addEventListener('close', () => dlg.remove());
  document.body.append(dlg);
  dlg.showModal();

  let st: Status;
  try {
    st = await api<Status>('/github/status');
  } catch (e) {
    return void body.replaceChildren(el('p', { className: 'gh-note error' }, (e as Error).message));
  }
  if (!dlg.isConnected) return;
  if (!st.connected) return notConnected(dlg, body, foot, st, list);
  connected(dlg, body, foot, st, list);
}

function notConnected(dlg: HTMLDialogElement, body: HTMLElement, foot: HTMLElement, st: Status, ids: string[]): void {
  if (!st.can_sign_in) {
    body.replaceChildren(el('p', { className: 'gh-note' }, 'GitHub is not connected. Set a token in the server environment (', el('code', {}, 'github.token_env'), ') or configure the kaihuman sign-in (', el('code', {}, 'github.login_url'), ').'));
    return;
  }
  body.replaceChildren(el('p', { className: 'gh-note' }, 'Sign in with the same GitHub account you use in kaihuman. The token stays on the mail server; this browser never sees it.'));
  const go = el('button', { type: 'button', className: 'btn btn-primary', textContent: 'Sign in with GitHub' });
  go.addEventListener('click', () => {
    try { sessionStorage.setItem(PENDING, ids.join(',')); } catch { /* reopen by hand */ }
    const f = el('form', { method: 'post', action: '/github/login' });
    document.body.append(f);
    f.submit();
  });
  foot.append(go);
  go.focus();
  void dlg;
}

function connected(dlg: HTMLDialogElement, body: HTMLElement, foot: HTMLElement, st: Status, ids: string[]): void {
  const mem = last();
  const many = ids.length > 1;
  const repos = el('datalist', { id: 'gh-repos' });
  const branches = el('datalist', { id: 'gh-branches' });
  const repo = el('input', { name: 'repo', required: true, autocomplete: 'off', spellcheck: false, placeholder: 'owner/name', value: mem.repo ?? st.repo });
  repo.setAttribute('list', repos.id);
  const branch = el('input', { name: 'branch', autocomplete: 'off', spellcheck: false, placeholder: 'default branch', value: mem.branch ?? st.branch });
  branch.setAttribute('list', branches.id);
  const path = el('input', { name: 'path', autocomplete: 'off', spellcheck: false, placeholder: 'repository root', value: mem.path ?? st.path });
  const format = el('select', { name: 'format' }, el('option', { value: 'files', textContent: 'One file per conversation' }), el('option', { value: 'combined', textContent: 'One combined file' }));
  if (ids.length > st.max_files) {
    format.value = 'combined';
    format.options[0].disabled = true;
    format.options[0].textContent += ` (max ${st.max_files})`;
  } else if (many && mem.format === 'combined') format.value = 'combined';
  const name = el('input', { name: 'name', autocomplete: 'off', spellcheck: false, value: `emails-${today()}.md` });
  const nameRow = row('File', name);
  const error = el('p', { className: 'gh-note error', hidden: true });
  error.setAttribute('role', 'alert');
  const sync = () => { nameRow.hidden = !many || format.value !== 'combined'; };
  format.addEventListener('change', sync);
  sync();
  body.replaceChildren(row('Repo', repo), row('Branch', branch), row('Folder', path), ...(many ? [row('Layout', format)] : []), nameRow, error, repos, branches);

  let known: Repo[] = [];
  void api<Repo[]>('/github/repos').then((r) => { known = r; fill(repos, r.map((x) => x.full_name)); }).catch(() => undefined);
  let loaded = '';
  const loadBranches = () => {
    const r = repo.value.trim();
    if (r === loaded || !/^[\w.-]+\/[\w.-]+$/.test(r)) return;
    loaded = r;
    const def = known.find((k) => k.full_name === r)?.default_branch;
    branch.placeholder = def ? `default (${def})` : 'default branch';
    void api<string[]>(`/github/branches?repo=${encodeURIComponent(r)}`).then((b) => { if (loaded === r) fill(branches, b); }).catch(() => fill(branches, []));
  };
  repo.addEventListener('change', loadBranches);
  repo.addEventListener('blur', loadBranches);
  loadBranches();

  const who = foot.querySelector('.gh-who');
  if (who) {
    who.textContent = st.source === 'kaihuman' ? `@${st.login} via kaihuman` : `@${st.login} (server token)`;
    if (st.source === 'kaihuman') {
      const out = el('button', { type: 'button', className: 'gh-link', textContent: 'Disconnect' });
      out.addEventListener('click', () => void api('/github/logout', { method: 'POST' }).catch(() => undefined).then(() => { dlg.close(); toast('GitHub disconnected'); }));
      who.append(' · ', out);
    }
  }
  const commit = el('button', { type: 'submit', className: 'btn btn-primary', textContent: 'Commit' });
  foot.append(commit);
  (repo.value ? commit : repo).focus();

  dlg.querySelector('form')?.addEventListener('submit', (e) => {
    e.preventDefault();
    if (commit.disabled) return;
    const fields: Record<string, string> = { ids: ids.join(','), repo: repo.value.trim(), branch: branch.value.trim(), path: path.value.trim(), format: many ? format.value : 'files' };
    if (fields.format === 'combined') fields.name = name.value.trim();
    commit.disabled = true;
    commit.textContent = 'Committing…';
    error.hidden = true;
    api<Result>('/export/github', { method: 'POST', body: new URLSearchParams(fields) })
      .then((res) => {
        const files = res.files ?? [];
        if (res.error) throw new Error(res.error);
        try { localStorage.setItem(LAST, JSON.stringify({ repo: fields.repo, branch: fields.branch, path: fields.path, format: fields.format })); } catch { /* not remembered */ }
        dlg.close();
        const what = files.length === 1 ? files[0].path : `${files.length} files`;
        const url = files.length === 1 ? files[0].url : `https://github.com/${res.repo}/tree/${encodeURIComponent(res.branch ?? '')}/${fields.path.replace(/^\/+|\/+$/g, '')}`;
        toast(`Committed ${what} to ${res.repo}@${res.branch}`, () => window.open(url, '_blank', 'noopener'), { label: 'Open', key: '↗' });
      })
      .catch((err: Error) => {
        error.textContent = err.message;
        error.hidden = false;
        commit.disabled = false;
        commit.textContent = 'Commit';
      });
  });
}

export function initGithubExport(): void {
  const onBulk = (e: Event) => {
    const d = (e as CustomEvent<{ ids?: (string | number)[] }>).detail;
    if (d?.ids?.length) void exportToGithub(d.ids);
  };
  window.addEventListener('bulk-export-github', onBulk);
  // Back from the kaihuman sign-in: tidy the URL and pick the export up again.
  const u = new URL(location.href);
  const back = u.searchParams.get('github');
  if (!back) return;
  u.searchParams.delete('github');
  history.replaceState(history.state, '', u);
  let pending = '';
  try { pending = sessionStorage.getItem(PENDING) ?? ''; sessionStorage.removeItem(PENDING); } catch { /* none */ }
  if (back !== 'connected') return void toast('GitHub sign-in failed; try again');
  toast('GitHub connected');
  if (pending) void exportToGithub(pending.split(','));
}
