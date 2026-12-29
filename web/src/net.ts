// v20 WP-C: retries for own actions and the "own action, last 3 s" set (pure part tested in
// `net.test.ts`), plus the sticky "could not be saved" toast with Retry.

/** Waits before the 2nd, 3rd and 4th try. */
export const DELAYS = [500, 1500, 4000] as const;

/** Worth another try: no answer at all, or a gateway / restart answer (502-504). Never 4xx. */
export const retryable = (r: number | 'network'): boolean => r === 'network' || (r >= 502 && r <= 504);

const wait = (ms: number) => new Promise<void>((res) => setTimeout(res, ms));

let busyHook: () => () => void = () => () => undefined;
/** progress.ts counts own-action requests in the top bar (kept out of this pure, tested module). */
export const setBusyHook = (h: () => () => void): void => { busyHook = h; };

/** Run `go` until it answers with a non-retryable status; `undefined` when it never got an answer. */
export async function withRetry(go: () => Promise<Response>, sleep: (ms: number) => Promise<void> = wait): Promise<Response | undefined> {
  const end = busyHook();
  try { return await tries(go, sleep); } finally { end(); }
}

async function tries(go: () => Promise<Response>, sleep: (ms: number) => Promise<void>): Promise<Response | undefined> {
  let last: Response | undefined;
  for (let i = 0; i <= DELAYS.length; i++) {
    if (i > 0) await sleep(DELAYS[i - 1]!);
    try {
      last = await go();
      if (!retryable(last.status)) return last;
    } catch {
      last = undefined;
    }
  }
  return last;
}

/** Ids touched within the last `ms` (SSE echoes of own actions do not refetch the list). */
export class Recent {
  private m = new Map<string, number>();
  private ms: number;
  constructor(ms: number) { this.ms = ms; }
  add(id: string, now = Date.now()): void {
    this.m.set(id, now);
    for (const [k, at] of this.m) if (now - at >= this.ms) this.m.delete(k);
  }
  has(id: string, now = Date.now()): boolean {
    const at = this.m.get(id);
    return at !== undefined && now - at < this.ms && now >= at;
  }
  /** Every id is recent (an empty set is not). */
  all(ids: Iterable<string>, now = Date.now()): boolean {
    let n = 0;
    for (const id of ids) { n++; if (!this.has(id, now)) return false; }
    return n > 0;
  }
}

export const own = new Recent(3000);

// ── Offline queue (native-feel; the queue itself is `offline-queue.ts`, a lazy chunk) ──────────
/** Requests waiting in the device queue (kept by `offline-queue.ts`): while any wait, new own
 * actions queue behind them, so the server sees them in order. */
export const backlog = { n: 0 };

/** Queue an own write for later; false when it may not be queued or the queue is not there. */
export async function queueLater(method: 'POST' | 'DELETE', url: string, body = ''): Promise<boolean> {
  const { queueable } = await import('./offline-core');
  const kind = queueable(method, url);
  if (!kind || kind === 'send') return false;
  try {
    const q = await import('./offline-queue');
    await q.enqueue({ kind, method, url, body });
    return true;
  } catch { return false; }
}

/** No network to try now: offline, or older writes still wait (keeps the order). */
export const queueFirst = (): boolean => !navigator.onLine || backlog.n > 0;

// ── Sticky toast (browser only) ───────────────────────────────────────────────────────────────
interface Failed { url: string; body: string }
const failed: Failed[] = [];

/** Remember a POST that failed for good; the sticky toast's Retry sends them again. */
export function failedPost(url: string, body: string, again: (f: Failed[]) => Promise<boolean>): void {
  if (!failed.some((f) => f.url === url && f.body === body)) failed.push({ url, body });
  // Own root above the normal toasts: a later toast (undo, inbox zero) must not replace it.
  let root = document.getElementById('sticky-root');
  if (!root) {
    root = document.createElement('div');
    root.id = 'sticky-root';
    root.setAttribute('aria-live', 'assertive');
    document.body.append(root);
  }
  const el = document.createElement('div');
  el.className = 'toast sticky';
  el.setAttribute('role', 'alert');
  const msg = document.createElement('span');
  msg.className = 'toast-body';
  msg.textContent = failed.length === 1 ? 'That change could not be saved.' : `${failed.length} changes could not be saved.`;
  const b = document.createElement('button');
  b.type = 'button';
  b.dataset.retry = '';
  b.textContent = 'Retry';
  const x = document.createElement('button');
  x.type = 'button';
  x.className = 'toast-close';
  x.setAttribute('aria-label', 'Dismiss');
  x.textContent = '×';
  x.addEventListener('click', () => { failed.length = 0; el.remove(); });
  b.addEventListener('click', () => {
    const batch = failed.splice(0);
    b.disabled = true;
    msg.textContent = 'Retrying…';
    void again(batch).then((ok) => {
      if (ok) { el.remove(); return; }
      b.disabled = false;
      msg.textContent = 'Still not saved. Check the connection.';
    });
  });
  el.append(msg, b, x);
  root.replaceChildren(el);
}
