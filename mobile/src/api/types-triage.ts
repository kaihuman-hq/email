// /api/v1 additions for triage (docs/plans/mobile2-plan.md section 3; server: server/src/web/api/model.rs).
// WP-M3 owns this file. `ApiTriage` grows the triage methods; types.ts merges it into `Api`.
// Routes WP-S4 serves but M3 calls (unsubscribe, rule from mail, rule create / preview / apply,
// sender category) are declared here; WP-M4 imports these shapes, never redeclares them.
import type { Container, Id, SearchOut, View, Who } from './types';

export type Op2 =
  | { op: 'mute' | 'needs'; ids: Id[]; on: boolean }
  | { op: 'remind'; ids: Id[]; at: number } // 0 clears
  | { op: 'label' | 'project'; ids: Id[]; add: string[]; remove: string[] }
  | { op: 'delete_after'; ids: Id[]; days: number; restore?: string } // days 0 cancels; restore "YYYY-MM-DD" (undo only)
  | { op: 'spam' | 'not_spam'; ids: Id[] }
  | { op: 'stack_move'; key: string; from: Container; to: Container; always?: boolean };

/** label: `?l=<label>`, project: `?p=<name>`; flat, keyset. */
export type View2 = View | 'spam' | 'trash' | 'needs-you' | 'sent' | 'label' | 'project';

/** Merged into State. */
export interface State2 { remind_at?: number; delete_on?: string }
/** Merged into Thread; `projects` omitted when empty. */
export interface Thread2 {
  projects?: string[];
  /** Sent view only: recipients of my newest message in the thread. */
  to?: Who[];
  /** Developer mail (GitHub / npm / crates.io): desktop's `.ref` and status chip. */
  dev?: Dev; category?: string; warn?: string; invite?: RowInvite;
}
export interface Dev {
  source: 'github' | 'npm' | 'crates'; repo?: string;
  kind: 'pr' | 'issue' | 'ci' | 'release' | 'security' | 'package' | 'account' | 'other';
  status: 'open' | 'merged' | 'closed' | 'failed' | 'passed' | 'info';
  ref?: string; title: string; needs?: string; status_label?: string;
}
export interface RowInvite { kind: 'invite' | 'update' | 'cancelled' | 'reply'; when?: string; answer?: 'yes' | 'maybe' | 'no' }
export interface Invite {
  title: string; start: number; end: number; all_day: boolean; where?: string;
  answer?: 'yes' | 'maybe' | 'no'; cancelled: boolean; can_answer: boolean;
}
/** Merged into ThreadDoc. */
export interface ThreadDoc2 { unsub: boolean; invite?: Invite }
/** Merged into SendIn (SendOut gains `send_at?`). */
export interface SendIn2 {
  mode?: 'new' | 'reply' | 'reply_all' | 'forward'; send_at?: number; after?: 'stay' | 'done' | 'waiting';
  project?: string; resend_of?: string;
}
/** Merged into DevicePut. */
export interface DevicePut2 { scope?: 'important' | 'all' }
export interface ConfigLabel { name: string; hue: number; n: number; unread: number }
export interface Config {
  kaihuman_url?: string; calendar: boolean; notify_scope: 'important' | 'all';
  categories: { id: string; label: string }[]; delete_after_days: number[];
  labels: ConfigLabel[];
  /** `[dev] label` (an app label: pickers hide it). */
  dev_label?: string;
}
export interface AgendaItem2 { id: string; start: number; end: number; all_day: boolean; title: string; where?: string; answer?: string }
export type RsvpAnswer = 'yes' | 'maybe' | 'no';
/** `POST /threads/{id}/rsvp` answer; `moved` = the thread left its container for Done (null when it was there). */
export interface RsvpOut { answer: RsvpAnswer; via: 'calendar' | 'mail'; moved: { from: Container; to: Container } | null }
/** `POST /threads/{id}/unsubscribe` (WP-S4). `link`: the app opens `url`. */
export interface UnsubOut { method: 'post' | 'mailto' | 'link'; url?: string; moved_to: Container }
/** `GET /drafts`: drafts of new mail (keys `new`, `new:<id>`). */
export interface DraftListed { key: string; subject: string; to: string; updated_at: number; origin: 'local' | 'gmail' }

// ── Smart rules (serde of the server's `Conditions` / `Action`) ─────────────────────
export type CondField = 'from' | 'to' | 'subject' | 'list_id' | 'header' | 'group_key' | 'has_label';
export type CondOp = 'contains' | 'equals' | 'regex' | 'starts_with' | 'ends_with' | 'not_contains' | 'is_empty' | 'not_empty';
export interface Cond { field: CondField; op: CondOp; value: string; header?: string; negate?: boolean }
export interface Conditions { match: 'all' | 'any'; conditions: Cond[] }
export type RuleAction =
  | { type: 'add_label' | 'remove_label'; label: string }
  | { type: 'archive' | 'mark_read' | 'move_to_dev' | 'delete' }
  | { type: 'move'; container: Container }
  | { type: 'set_needs_action'; value: boolean }
  | { type: 'delete_after'; days: number };
export interface RuleInput { name: string; enabled: boolean; conditions: Conditions; actions: RuleAction[] }
export interface Rule extends RuleInput { id: string; position: number }
/** `POST /rules/preview`, `POST /rules/{id}/apply`: `threads` holds at most 50 ids. */
export interface RuleMatch { n: number; threads: Id[] }
export interface RuleFacts {
  from_addr: string; from_name: string; subject: string; list_id?: string; to_own?: string;
  group_key?: string; group_title?: string;
}
export interface RuleCandidate { id: string; label: string; group?: string; checked: boolean; condition: Cond }
/** `GET /rules/from-thread/{id}` (WP-S4). */
export interface FromThread { facts: RuleFacts; candidates: RuleCandidate[]; name: string }
/** `PUT /senders/category` (WP-S4). */
export interface CategoryOut { category?: string; source: 'manual' | 'auto' | 'none' }

/** Triage methods of the Api (WP-M3). */
export interface ApiTriage {
  config(): Promise<Config>;
  rsvp(id: Id, answer: RsvpAnswer): Promise<RsvpOut>;
  agenda(tzo: number, days: number): Promise<{ connected: boolean; items: AgendaItem2[] }>;
  unsubscribe(id: Id): Promise<UnsubOut>;
  /** Download URL of attachment `n` of message `msg` (Bearer header on a real server). */
  attachmentUrl(msg: Id, n: number): string;
  drafts: { list(): Promise<DraftListed[]> };
  uploadDel(id: string): Promise<void>;
  ruleFromThread(id: Id): Promise<FromThread>;
  rulePreview(conditions: Conditions): Promise<RuleMatch>;
  ruleCreate(input: RuleInput): Promise<Rule>;
  ruleApply(id: string): Promise<RuleMatch>;
  setCategory(addr: string, category: string | null, domain?: boolean): Promise<CategoryOut>;
  /** `GET /senders/category?addr=`: the sender's current category (manual, auto or none). */
  senderCategory(addr: string): Promise<CategoryOut>;
  /** Search in Gmail (`GET /search?gmail=1`): the fallback button on an empty result. */
  searchGmail(q: string): Promise<SearchOut>;
}
