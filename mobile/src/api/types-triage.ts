// /api/v1 additions for triage (docs/plans/mobile2-plan.md section 3; server: server/src/web/api/model.rs).
// WP-M3 owns this file. `ApiTriage` grows the triage methods; types.ts merges it into `Api`.
import type { Container, Id, View } from './types';

export type Op2 =
  | { op: 'mute' | 'needs'; ids: Id[]; on: boolean }
  | { op: 'remind'; ids: Id[]; at: number } // 0 clears
  | { op: 'label' | 'project'; ids: Id[]; add: string[]; remove: string[] }
  | { op: 'delete_after'; ids: Id[]; days: number; restore?: string } // days 0 cancels; restore "YYYY-MM-DD" (undo only)
  | { op: 'spam' | 'not_spam'; ids: Id[] }
  | { op: 'stack_move'; key: string; from: Container; to: Container; always?: boolean };

/** label: `?l=<label>`, project: `?p=<name>`; flat, keyset. */
export type View2 = View | 'spam' | 'trash' | 'needs-you' | 'label' | 'project';

/** Merged into State. */
export interface State2 { remind_at?: number; delete_on?: string }
/** Merged into Thread; `projects` omitted when empty. */
export interface Thread2 { projects?: string[] }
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
export interface Config {
  kaihuman_url?: string; calendar: boolean; notify_scope: 'important' | 'all';
  categories: { id: string; label: string }[]; delete_after_days: number[];
  labels: { name: string; hue: number; n: number; unread: number }[];
}
export interface AgendaItem2 { id: string; start: number; end: number; all_day: boolean; title: string; where?: string; answer?: string }
/** `POST /threads/{id}/rsvp` answer; `moved` = the thread left its container for Done (null when it was there). */
export interface RsvpOut { answer: 'yes' | 'maybe' | 'no'; via: 'calendar' | 'mail'; moved: { from: Container; to: Container } | null }

/** Triage methods of the Api (WP-M3 fills it). */
// eslint-disable-next-line @typescript-eslint/no-empty-object-type
export interface ApiTriage {}
