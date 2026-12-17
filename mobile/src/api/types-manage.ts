// /api/v1 additions for the manage screens (docs/plans/mobile2-plan.md section 3, WP-S4 table).
// WP-M4 owns this file: shapes of activity, projects, rules, outbox, prefs, signatures, senders,
// sync problems, and the `ApiManage` methods; types.ts merges it into `Api`.
import type { Container, Prefs, SendIn, Upload } from './types';
import type { Rule, RuleAction, RuleInput } from './types-triage';

// ---- Activity (GET /activity?tzo=&range=) ----
export type ActivityRange = '24h' | '7d' | '4w';
export interface ReportTop { addr: string; name: string; n: number }
export interface Report {
  received: number; sent: number; rules: number; archived: number; deleted: number; spam: number; senders: number;
  busiest?: { hour: number; n: number }; top: ReportTop[]; others?: { n: number; senders: number }; compare?: string;
}
export interface RuleRun { at: number; thread: string; from: string; subject: string; actions: string[] }
export interface RuleActivity { rule_id: string; name: string; total: number; last_at: number; actions: string[]; runs: RuleRun[] }
export interface Activity {
  /** `first_day` = "YYYY-MM-DD" of `days[0]`; `levels[i]` 0..4 for `days[i]`. */
  heat: { first_day: string; days: number[]; levels: number[] };
  report: { yesterday: Report; week: Report };
  /** `[unix bucket start, n]`, oldest first. */
  arrivals: [number, number][];
  rules: RuleActivity[];
}

// ---- Projects ----
export interface Project { name: string; threads: number; unread_threads: number; last_at?: number; contacts: number; hue: number; editable: boolean }
export interface ProjectContact { addr: string; name: string; sent: number; recv: number; last_at: number; mine: boolean }

// ---- Rules ----
export type RuleField = 'from' | 'to' | 'subject' | 'list_id' | 'header' | 'group_key' | 'has_label';
export type RuleOp = 'contains' | 'equals' | 'regex' | 'starts_with' | 'ends_with' | 'not_contains' | 'is_empty' | 'not_empty';
export interface RuleCond { field: RuleField; op: RuleOp; value: string; header?: string; negate?: boolean }
export interface RuleConds { match: 'all' | 'any'; conditions: RuleCond[] }
export interface RulePreview { n: number; threads: string[] }
export interface SenderRule { addr: string; decision: 'allow' | 'block'; target?: string; n: number }

// ---- Outbox ----
export interface Scheduled { id: string; to: string[]; subject: string; send_at: number }
export interface Failed { id: string; to: string[]; subject: string; error: string; at: number }
export interface Unfiled { id: string; subject: string; error?: string }
export interface Outbox { scheduled: Scheduled[]; failed: Failed[]; unfiled: Unfiled[] }
export type Resend = SendIn & { uploads?: Upload[] | string[] };

// ---- Sync problems (GET /sync/problems) ----
/** One parked Gmail change; `kind` labels / flags; `add` / `remove` = label names or IMAP flags. */
export interface SyncProblem {
  id: string; thread?: string; subject?: string; kind: 'labels' | 'flags'; add: string[]; remove: string[];
  tries: number; error?: string; at: number;
}

// ---- Settings ----
export interface Signature { addr: string; markdown: string; new_mail: boolean; replies: boolean }
/** The names `PUT /prefs` accepts. */
export interface PrefsPut {
  after_send?: 'stay' | 'done' | 'waiting'; start?: string; undo_seconds?: number; theme?: string;
  /** Inbox zero (zero plan F4 / F7): "0" = off (strings, like the server); `sweep_at` local "HH:MM" or "" (off), `tzo` sent with it. */
  feed_expire_days?: string; records_expire_days?: string; sweep_at?: string; tzo?: number;
}

/** Manage methods of the Api. Routes M3 declares (config, agenda, drafts list, rule-from-thread,
 * rule preview / create / apply, category, unsubscribe) live in ApiTriage; screens reach them there. */
export interface ApiManage {
  activity(tzo: number, range: ActivityRange): Promise<Activity>;
  projects: {
    list(): Promise<{ items: Project[] }>;
    create(name: string): Promise<{ project: Project }>;
    rename(from: string, to: string): Promise<{ project: Project }>;
    contacts(p: string): Promise<{ items: ProjectContact[] }>;
  };
  rules: {
    list(): Promise<{ smart: Rule[]; sender_total: number }>;
    update(id: string, input: RuleInput): Promise<Rule>;
    del(id: string): Promise<void>;
    /** `position`: new 1-based rank (server `smart_rules::move_to`). */
    state(id: string, s: { enabled?: boolean; position?: number }): Promise<Rule>;
  };
  senderRules(q?: string, after?: string): Promise<{ items: SenderRule[]; next: string | null }>;
  outbox: {
    get(): Promise<Outbox>;
    sendNow(id: string): Promise<void>;
    discard(id: string): Promise<void>;
    refile(id: string): Promise<{ filed: boolean }>;
    resend(id: string): Promise<Resend>;
  };
  /** Same answer as v1 `prefs()`; the fixture back end keeps its own (v1 `prefs()` there is empty). */
  prefsGet(): Promise<Prefs>;
  prefsPut(p: PrefsPut): Promise<Prefs>;
  signatures: {
    list(): Promise<{ items: Signature[] }>;
    put(addr: string, s: Omit<Signature, 'addr'>): Promise<Signature>;
  };
  syncProblem: { list(): Promise<{ items: SyncProblem[] }>; retry(id: string): Promise<void>; drop(id: string): Promise<void> };
}
