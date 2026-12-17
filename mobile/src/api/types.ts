// /api/v1 shapes. Copy of docs/plans/mobile-plan.md section 3 and server/src/web/api/model.rs:
// a change here needs the same change in both. v2 additions live in types-triage.ts (WP-M3) and
// types-manage.ts (WP-M4); this file merges them (`Api = ApiCore & ApiTriage & ApiManage`).
import type { ApiTriage, DevicePut2, Op2, SendIn2, State2, Thread2, ThreadDoc2, View2 } from './types-triage';
import type { ApiManage } from './types-manage';
import type { ApiZero, OpResultZero, OpZero } from './types-zero';

export type * from './types-triage';
export type * from './types-manage';
export type * from './types-zero';

export type Id = string;
export type View =
  | 'screener' | 'needs-answer' | 'waiting' | 'feed' | 'paper-trail' | 'done'
  | 'todos' | 'set-aside' | 'snoozed';
export type Container = 'screener' | 'needs-answer' | 'waiting' | 'feed' | 'paper-trail' | 'done';

export interface Who { name: string; addr: string; mine: boolean; tile?: Tile }
export interface Tile { text: string; hue?: number; svc?: string; ring: 'hi' | 'mid' | 'lo' | 'me' }
export interface State extends State2 { todo: boolean; aside: boolean; snoozed_until?: number; muted: boolean }
export interface Thread extends Thread2 {
  t: 'thread'; id: Id; subject: string; snippet: string; at: number; unread: boolean;
  n: number; container: Container; from: Who; att: boolean; needs: boolean;
  labels: string[]; state: State; stack?: { key: string; title: string };
  excerpt?: string; // search only, <mark>…</mark> inside
}
export interface Stack {
  t: 'stack'; key: string; title: string; kind: string; n: number; unread: number;
  at: number; newest: Thread;
}
export type Item = Thread | Stack;

export interface Counts { [view: string]: { total: number; unread: number } }
export type SectionKey = 'needs-you' | 'todo' | 'due' | 'stale' | 'problems';
export interface AgendaEvent { start: number; end: number; all_day: boolean; title: string; where?: string }
export interface Section {
  key: SectionKey; title: string; total: number; items: Item[];
  notes?: { [id: string]: string };
}
export interface Home {
  open: number; needs_you: number; handled_today: number; counts: Counts;
  zero: { streak: number; best: number; done_today: boolean };
  sync: { backfill_done: boolean; stored: number; last_at: number };
  screener: { senders: number; tiles: Tile[] };
  agenda: AgendaEvent[];
  sections: Section[];
  next_wake?: number;
}
export interface ListPage { items: Item[]; next: string | null; asof: string; total: number }
export interface Sender {
  addr: string; name: string; domain: string; n: number; subjects: string[];
  category?: string; warn?: string; tile: Tile; thread_ids: Id[];
  /** F5: where a let-in should go by the sender's kind (machine mail); absent for people. */
  suggest?: 'feed' | 'paper-trail' | 'done';
}
export interface Att { n: number; name: string; type: string; size?: number }
export interface Msg {
  id: Id; from: Who; to: string[]; cc: string[]; at: number; read: boolean;
  text: string; has_html: boolean; show_html: boolean; blocked_images: boolean;
  trackers: string[]; attachments: Att[];
}
export interface ThreadDoc extends ThreadDoc2 {
  thread: Thread; messages: Msg[]; // oldest first
  reply: { from: string; to: string[]; cc: string[]; subject: string };
}
export interface Identity { addr: string; name: string; via: string; default: boolean; signature?: string }

export type Op = OpV1 | Op2 | OpZero;
export type OpV1 =
  | { op: 'done' | 'trash' | 'untrash' | 'read' | 'unread' | 'unsnooze'; ids: Id[] }
  | { op: 'move'; ids: Id[]; to: Container; always?: boolean }
  | { op: 'snooze'; ids: Id[]; until: number }
  | { op: 'todo' | 'aside'; ids: Id[]; on: boolean; prev?: Container }
  | { op: 'screen'; addr: string; decision: 'allow' | 'block'; target?: 'needs-answer' | 'feed' | 'paper-trail' | 'done' }
  | { op: 'stack_done' | 'stack_trash'; key: string; from: Container };
export interface OpResult extends OpResultZero { ok: boolean; error?: string; undo?: Op[] }
export interface ActionsOut { results: OpResult[]; counts: Counts; open: number; needs_you: number }

export interface SendIn extends Omit<SendIn2, 'mode'> {
  from: string; to: string[]; cc?: string[]; bcc?: string[]; subject: string;
  body: string; thread?: Id; mode: 'new' | 'reply' | 'reply_all' | 'forward';
  quote: 'below' | 'none'; uploads?: string[]; draft_key?: string; tzo: number;
}
export interface SendOut { outbox_id: string; undo_until: number; moved_to?: Container; send_at?: number }

export interface Meta { api: number; name: string; build: string; demo: boolean }
export interface PairOut { token: string; device_id: string }
export interface DevicePut extends DevicePut2 { apns_token?: string; apns_env?: 'sandbox' | 'production'; hide_content?: boolean }
export interface SearchOut { items: Thread[]; next: string | null; did_you_mean?: string; notice?: string }
export interface Draft { key: string; [field: string]: unknown }
export interface Suggestion { name: string; addr: string }
export interface Upload { id: string; name: string; size: number; type: string }
export type Prefs = Record<string, unknown>;
export type LiveEvent = { type: string; data?: string };

export interface ApiError { error: { code: string; message: string } }

/** Both back ends (http, fixture) implement this; screens never call fetch. */
export type Api = ApiCore & ApiTriage & ApiManage & ApiZero;

/** The v1 methods (http.ts / fixture-core.ts); triage / manage methods come from their own files. */
export interface ApiCore {
  meta(): Promise<Meta>;
  pair(code: string, device: string): Promise<PairOut>;
  home(tzo: number): Promise<Home>;
  /** `l` = label (view `label`), `p` = project (view `project`). */
  list(view: View2, q?: { after?: string; asof?: string; n?: number; stack?: string; l?: string; p?: string }): Promise<ListPage>;
  screener(): Promise<{ senders: Sender[] }>;
  thread(id: Id): Promise<ThreadDoc>;
  htmlUrl(msg: Id, images: boolean): string;
  actions(ops: Op[]): Promise<ActionsOut>;
  search(q: string, snap?: string, n?: number): Promise<SearchOut>;
  send(input: SendIn): Promise<SendOut>;
  cancelSend(outboxId: string): Promise<void>;
  identities(): Promise<{ identities: Identity[] }>;
  draft: {
    get(key: string): Promise<Draft | null>;
    put(key: string, body: Record<string, unknown>): Promise<void>;
    del(key: string): Promise<void>;
  };
  upload(name: string, type: string, bytes: Blob | ArrayBuffer): Promise<Upload>;
  suggest(q: string): Promise<Suggestion[]>;
  prefs(): Promise<Prefs>;
  zeroTick(day: string): Promise<unknown>;
  device: { put(d: DevicePut): Promise<void>; del(): Promise<void> };
  /** Live events (SSE). Returns a stop function. */
  events(onEvent: (e: LiveEvent) => void): () => void;
}
