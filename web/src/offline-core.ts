// Offline (native-feel): pure rules of the device queue (`offline-queue.ts`), tested in
// `offline-core.test.ts`. The queue holds own actions and mail written without a connection
// and sends them in order once the network answers.

/** One queued request. `send` is a mail (`POST /send` with its `client_key`), `draft` a draft
 * delete, `action` everything else (moves, deletes, read state, labels). */
export interface Item {
  id?: number;
  kind: 'action' | 'send' | 'draft';
  method: 'POST' | 'DELETE';
  url: string;
  /** URL-encoded form body ('' for none). */
  body: string;
  /** Unix ms when it was queued. */
  at: number;
  /** Send only: "to ana@x.com" for toasts. */
  label?: string;
  /** Send only: the page-local id its undo toast uses (`local-<n>`). */
  local?: string;
  /** Send only: refused by the server (kept so the mail is not lost; "Open" brings it back). */
  refused?: string;
}

export type Outcome = 'sent' | 'wait' | 'signed-out' | 'refused';

/** What a replay answer means: no answer, 502-504, 409 on a send whose first try is still being
 * handled, and 429 wait for the next try; 401 stops until sign-in; other errors drop the item
 * (a send is kept as refused). */
export function outcome(status: number | 'network', kind: Item['kind']): Outcome {
  if (status === 'network' || (status >= 502 && status <= 504) || status === 429) return 'wait';
  if (status === 409 && kind === 'send') return 'wait';
  if (status === 401) return 'signed-out';
  if (status >= 200 && status < 300) return 'sent';
  if (kind === 'draft' && status === 404) return 'sent'; // already gone
  return 'refused';
}

/** Requests the queue may hold: own writes to threads and the draft delete. Stack moves, rules
 * and settings need the server's answer and are never queued. */
export function queueable(method: string, url: string): Item['kind'] | null {
  const p = url.split('?')[0]!;
  if (method === 'POST' && p === '/send') return 'send';
  if (method === 'DELETE' && /^\/drafts\/[^/]+$/.test(p)) return 'draft';
  if (method === 'POST' && /^\/threads\/\d+\/(container|trash|untrash|read|labels|needs-action|dev|pin|mute)$/.test(p)) return 'action';
  return null;
}

/** Banner text for the waiting items ('' for none). */
export function waitText(items: Pick<Item, 'kind' | 'refused'>[]): string {
  const live = items.filter((i) => !i.refused);
  const mail = live.filter((i) => i.kind === 'send').length;
  const acts = live.filter((i) => i.kind === 'action').length;
  const parts: string[] = [];
  if (mail) parts.push(mail === 1 ? '1 mail waits' : `${mail} mails wait`);
  if (acts) parts.push(acts === 1 ? '1 change waits' : `${acts} changes wait`);
  return parts.join(', ');
}

/** "to ana@x.com" / "to ana@x.com and 2 more" from a send body. */
export function sendLabel(body: string): string {
  const to = new URLSearchParams(body).get('to') ?? '';
  const all = to.split(',').map((s) => s.trim()).filter(Boolean);
  if (!all.length) return '';
  const first = /<([^>]+)>/.exec(all[0]!)?.[1] ?? all[0]!;
  return all.length === 1 ? `to ${first}` : `to ${first} and ${all.length - 1} more`;
}
